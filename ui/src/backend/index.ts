import type { Backend } from './types'

export * from './types'

// No Tauri a página tem __TAURI_INTERNALS__; no Electron (nodeIntegration), window.require; no navegador usa a simulação.
let current: Backend | null = null

export async function initBackend(): Promise<Backend> {
  if (current) return current
  const w = window as unknown as { require?: unknown; __TAURI_INTERNALS__?: unknown }
  if (w.__TAURI_INTERNALS__) {
    current = await (await import('./tauri')).createTauriBackend()
  } else if (typeof w.require === 'function') {
    current = (await import('./electron')).createElectronBackend()
  } else {
    current = (await import('./mock')).createMockBackend()
  }
  return current
}

export function backend(): Backend {
  if (!current) throw new Error('Backend ainda não iniciado')
  return current
}
