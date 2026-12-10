// Backend do launcher em Tauri. Fase 1: janela e configurações vêm do Rust; o resto ainda é a simulação
// (mock.ts) e é trocado método a método nas Fases 2 a 5.
import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { createMockBackend } from './mock'
import type { Backend, GameSettings, LauncherSettings } from './types'

type Snapshot = {
  appVersion: string
  firstLaunch: boolean
  launcherSettings: LauncherSettings
  gameSettings: GameSettings
  language: string | null
  maximized: boolean
}

export async function createTauriBackend(): Promise<Backend> {
  // As leituras do contrato são síncronas: saem deste retrato, e cada alteração atualiza o retrato e manda o comando.
  const snap = await invoke<Snapshot>('boot_snapshot')
  const mock = createMockBackend()
  const win = getCurrentWindow()
  const fail = (cmd: string) => (e: unknown) => console.error(`[tauri] ${cmd}`, e)

  return {
    ...mock,
    kind: 'tauri',
    appVersion: snap.appVersion,
    isDev: import.meta.env.DEV,

    async boot() {
      const r = await mock.boot()
      if (!r.ok) return r
      if (snap.maximized) await win.maximize()
      return { ok: true, firstLaunch: snap.firstLaunch }
    },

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
