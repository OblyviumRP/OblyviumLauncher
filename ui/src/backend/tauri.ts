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

export async function createTauriBackend(): Promise<Backend> {
  // As leituras do contrato são síncronas: saem deste retrato, e cada alteração atualiza o retrato e manda o comando.
  const snap = await invoke<Snapshot>('boot_snapshot')
  const mock = createMockBackend()
  const win = getCurrentWindow()
  const fail = (cmd: string) => (e: unknown) => console.error(`[tauri] ${cmd}`, e)
  let view: DistroView | null = null
  const show = (v: DistroView) => {
    view = v
    snap.gameSettings = v.gameSettings
  }
  const send = (cmd: string, args: Record<string, unknown>) => invoke<DistroView>(cmd, args).then(show)

  return {
    ...mock,
    kind: 'tauri',
    appVersion: snap.appVersion,
    isDev: import.meta.env.DEV,

    async boot() {
      try {
        show(await invoke<DistroView>('load_distribution'))
      } catch (e) {
        return { ok: false, message: String(e) }
      }
      if (snap.maximized) await win.maximize()
      return { ok: true, firstLaunch: snap.firstLaunch }
    },
    async refreshDistribution() {
      show(await invoke<DistroView>('load_distribution'))
    },

    servers: () => view?.servers ?? [],
    selectedServerId: () => view?.selectedServerId ?? null,
    selectServer(id) {
      if (view) view.selectedServerId = id
      send('select_server', { id }).catch(fail('select_server'))
    },
    profiles: (serverId) => view?.profiles[serverId]?.list ?? [],
    selectedProfileId: (serverId) => view?.profiles[serverId]?.selected ?? DEFAULT_PROFILE,
    selectProfile(serverId, profileId) {
      const entry = view?.profiles[serverId]
      if (entry) entry.selected = profileId
      send('select_profile', { serverId, profileId }).catch(fail('select_profile'))
    },
    updateProfile(serverId, profileId, o) {
      const p = view?.profiles[serverId]?.list.find((x) => x.id === profileId)
      if (p && o.name !== undefined) p.name = o.name.trim()
      if (p && o.icon !== undefined && PROFILE_ICONS.some((i) => i.name === o.icon)) p.icon = o.icon
      send('update_profile', { serverId, profileId, name: o.name ?? null, icon: o.icon ?? null }).catch(fail('update_profile'))
    },
    async removeProfile(serverId, profileId) {
      try {
        await send('remove_profile', { serverId, profileId })
      } catch (e) {
        throw new UserError('Não foi possível excluir o perfil', String(e))
      }
    },
    profileIcons: () => PROFILE_ICONS,
    validateProfileName(name) {
      const n = name.trim().length
      return n >= 1 && n <= 32 ? null : 'Use de 1 a 32 caracteres.'
    },
    packMods: (serverId, profileId) => view?.packMods[configKey(serverId, profileId)] ?? [],
    setPackModEnabled(serverId, profileId, path, enabled) {
      let list = view?.packMods[configKey(serverId, profileId)]
      for (const id of path.slice(0, -1)) list = list?.find((m) => m.id === id)?.children
      const mod = list?.find((m) => m.id === path[path.length - 1])
      if (mod) mod.enabled = enabled
      send('set_pack_mod_enabled', { serverId, profileId, path, enabled }).catch(fail('set_pack_mod_enabled'))
    },
    profileSettings: (serverId, profileId) =>
      view?.profileSettings[configKey(serverId, profileId)] ?? { javaPath: null, javaSupported: '' },

    launcherSettings: () => ({ ...snap.launcherSettings }),
    setLauncherSetting(key, value) {
      snap.launcherSettings = { ...snap.launcherSettings, [key]: value }
      invoke<LauncherSettings>('set_launcher_setting', { key, value })
        .then((s) => { snap.launcherSettings = s })
        .catch(fail('set_launcher_setting'))
    },
    gameSettings: () => ({ ...snap.gameSettings }),
    setGameSetting(key, value) {
      snap.gameSettings = { ...snap.gameSettings, [key]: value }
      invoke<GameSettings>('set_game_setting', { key, value })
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
