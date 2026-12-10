// Backend do launcher em Tauri. Fase 2a: janela, configurações, servidores, perfis e mods do modpack vêm do
// Rust; o resto ainda é a simulação (mock.ts) e é trocado método a método nas fases seguintes.
import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { createMockBackend } from './mock'
import { PROFILE_ICONS } from './profile-icons'
import { UserError } from './types'
import type { Backend, GameSettings, LauncherSettings, PackMod, ProfileInfo, ProfileSettings, ServerInfo } from './types'

type Snapshot = {
  appVersion: string
  firstLaunch: boolean
  launcherSettings: LauncherSettings
  gameSettings: GameSettings
  language: string | null
  maximized: boolean
}

/** O que a tela lê da distribuição (DistroView do Rust); chaves de packMods e profileSettings por configKey. */
type DistroView = {
  servers: ServerInfo[]
  selectedServerId: string | null
  profiles: Record<string, { selected: string; list: ProfileInfo[] }>
  packMods: Record<string, PackMod[]>
  profileSettings: Record<string, ProfileSettings>
  gameSettings: GameSettings
}

const DEFAULT_PROFILE = 'padrao'
const configKey = (serverId: string, profileId: string) => (profileId === DEFAULT_PROFILE ? serverId : `${serverId}@${profileId}`)
const nameError = (name: string) => {
  const n = name.trim().length
  return n >= 1 && n <= 32 ? null : 'Use de 1 a 32 caracteres.'
}

/** Como packmods::tree no Rust: um filho só está disponível se o pai está disponível e ligado. */
function setAvailability(mods: PackMod[], parentActive: boolean) {
  for (const m of mods) {
    m.available = parentActive
    setAvailability(m.children, parentActive && m.enabled)
  }
}

export async function createTauriBackend(): Promise<Backend> {
  // As leituras do contrato são síncronas: saem deste retrato, e cada alteração atualiza o retrato e manda o comando.
  const snap = await invoke<Snapshot>('boot_snapshot')
  const mock = createMockBackend()
  const win = getCurrentWindow()
  const fail = (cmd: string) => (e: unknown) => console.error(`[tauri] ${cmd}`, e)
  let view: DistroView | null = null
  // Último estado que o Rust confirmou: é para ele que a visão volta quando um comando falha.
  let confirmed: DistroView | null = null
  const show = (v: DistroView) => {
    view = v
    confirmed = structuredClone(v)
    snap.gameSettings = v.gameSettings
  }
  // Uma fila só: o Rust recebe e responde as mudanças na ordem em que foram feitas.
  let queue: Promise<unknown> = Promise.resolve()
  const enqueue = <T,>(run: () => Promise<T>): Promise<T> => {
    const p = queue.catch(() => {}).then(run)
    queue = p
    return p
  }
  let seq = 0
  /** Aplica a mudança na visão na hora e manda o comando; se falhar e for a última mudança, volta a visão. */
  const send = (cmd: string, args: Record<string, unknown>, change?: (v: DistroView) => void) => {
    const id = ++seq
    if (view && change) change(view)
    return enqueue(() => invoke<DistroView>(cmd, args)).then(show, (e) => {
      // A fila roda um comando por vez: sendo o último, todos os anteriores já terminaram e `confirmed` é o do Rust.
      if (id === seq) view = confirmed && structuredClone(confirmed)
      throw e
    })
  }
  const load = () => enqueue(() => invoke<DistroView>('load_distribution')).then(show)

  return {
    ...mock,
    kind: 'tauri',
    appVersion: snap.appVersion,
    isDev: import.meta.env.DEV,

    async boot() {
      try {
        await load()
      } catch (e) {
        return { ok: false, message: String(e) }
      }
      if (snap.maximized) await win.maximize()
      return { ok: true, firstLaunch: snap.firstLaunch }
    },
    async refreshDistribution() {
      await load()
    },

    servers: () => view?.servers ?? [],
    selectedServerId: () => view?.selectedServerId ?? null,
    selectServer(id) {
      send('select_server', { id }, (v) => { v.selectedServerId = id }).catch(fail('select_server'))
    },
    profiles: (serverId) => view?.profiles[serverId]?.list ?? [],
    selectedProfileId: (serverId) => view?.profiles[serverId]?.selected ?? DEFAULT_PROFILE,
    selectProfile(serverId, profileId) {
      send('select_profile', { serverId, profileId }, (v) => {
        const entry = v.profiles[serverId]
        if (entry) entry.selected = profileId
      }).catch(fail('select_profile'))
    },
    updateProfile(serverId, profileId, o) {
      const changes: Partial<ProfileInfo> = {}
      if (o.name !== undefined && nameError(o.name) == null) changes.name = o.name.trim()
      if (o.icon !== undefined && PROFILE_ICONS.some((i) => i.name === o.icon)) changes.icon = o.icon
      send('update_profile', { serverId, profileId, name: o.name ?? null, icon: o.icon ?? null }, (v) => {
        const entry = v.profiles[serverId]
        // Lista e perfil novos: quem compara por referência vê a mudança.
        if (entry) entry.list = entry.list.map((x) => (x.id === profileId ? { ...x, ...changes } : x))
      }).catch(fail('update_profile'))
    },
    async removeProfile(serverId, profileId) {
      try {
        await send('remove_profile', { serverId, profileId })
      } catch (e) {
        throw new UserError('Não foi possível excluir o perfil', String(e))
      }
    },
    profileIcons: () => PROFILE_ICONS,
    validateProfileName: nameError,
    packMods: (serverId, profileId) => view?.packMods[configKey(serverId, profileId)] ?? [],
    setPackModEnabled(serverId, profileId, path, enabled) {
      send('set_pack_mod_enabled', { serverId, profileId, path, enabled }, (v) => {
        let list: PackMod[] | undefined = v.packMods[configKey(serverId, profileId)]
        for (const id of path.slice(0, -1)) list = list?.find((m) => m.id === id)?.children
        const mod = list?.find((m) => m.id === path[path.length - 1])
        if (!mod) return
        mod.enabled = enabled
        setAvailability(mod.children, mod.available && enabled)
      }).catch(fail('set_pack_mod_enabled'))
    },
    profileSettings: (serverId, profileId) =>
      view?.profileSettings[configKey(serverId, profileId)] ?? { javaPath: null, javaSupported: '' },

    launcherSettings: () => ({ ...snap.launcherSettings }),
    setLauncherSetting(key, value) {
      snap.launcherSettings = { ...snap.launcherSettings, [key]: value }
      enqueue(() => invoke<LauncherSettings>('set_launcher_setting', { key, value }))
        .then((s) => { snap.launcherSettings = s })
        .catch(fail('set_launcher_setting'))
    },
    gameSettings: () => ({ ...snap.gameSettings }),
    setGameSetting(key, value) {
      snap.gameSettings = { ...snap.gameSettings, [key]: value }
      enqueue(() => invoke<GameSettings>('set_game_setting', { key, value }))
        .then((s) => { snap.gameSettings = s })
        .catch(fail('set_game_setting'))
    },
    language: () => snap.language,
    setLanguage(lang) {
      snap.language = lang
      invoke('set_language', { lang }).catch(fail('set_language'))
    },
    openDataFolder() {
      invoke('open_data_folder').catch(fail('open_data_folder'))
    },

    toggleMaximize() {
      void win.toggleMaximize()
    },
    onWindowMaximized(cb) {
      let last: boolean | null = null
      const emit = async () => {
        const maximized = await win.isMaximized()
        if (maximized === last) return
        // A primeira leitura só informa; as seguintes também guardam para a próxima abertura.
        if (last !== null) invoke('set_maximized', { maximized }).catch(fail('set_maximized'))
        last = maximized
        cb(maximized)
      }
      void emit()
      void win.onResized(() => void emit())
    },
    windowMinimize() {
      void win.minimize()
    },
    windowClose() {
      void win.close()
    },
  }
}
