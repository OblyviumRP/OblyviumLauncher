import { beforeEach, describe, expect, it, vi } from 'vitest'

const { onUpdate, installUpdate, selectAccount, validateSelectedAccount } = vi.hoisted(() => ({ onUpdate: vi.fn(), installUpdate: vi.fn(), selectAccount: vi.fn(), validateSelectedAccount: vi.fn() }))
const { verifyFiles, switchModpack, toastSuccess, launch, openGames, reattachGame, prefetchServer, openExternal, helpLink, preparingTarget, selectServer } = vi.hoisted(() => ({ selectServer: vi.fn(), preparingTarget: vi.fn(async (): Promise<string | null> => null), verifyFiles: vi.fn(), switchModpack: vi.fn(), toastSuccess: vi.fn(), launch: vi.fn(), openGames: vi.fn(), reattachGame: vi.fn(), prefetchServer: vi.fn(), openExternal: vi.fn(), helpLink: vi.fn() }))

vi.mock('sonner', () => ({ toast: Object.assign(vi.fn(), { success: toastSuccess, error: vi.fn(), warning: vi.fn() }) }))
vi.mock('@/backend', () => ({
  UserError: class extends Error {},
  backend: () => ({ onUpdate, installUpdate, boot: async () => ({ ok: true }), pendingCrashReport: async () => null, onWindowMaximized: vi.fn(), pollFeed: async () => [], selectAccount, validateSelectedAccount, accounts: () => [], selectedAccountId: () => 'A', preparingTarget, selectServer, selectedProfileId: () => 'p', prepareLaunchFailureReport: async () => null, appVersion: '6.0.0', openExternal, helpLink, verifyFiles, switchModpack, launch, openGames, reattachGame, prefetchServer, profiles: () => [{ id: 'p', name: 'Perfil', icon: 'x', isDefault: false }], listServers: vi.fn().mockResolvedValue({ servers: [] }), checkForUpdateNow: async () => 'none', vulkanProblem: async () => false, memoryWarning: async () => null, reloadInstances: async () => [], servers: () => [], selectedServerId: () => null }),
}))

const { useLauncher, reattachGames, askForHelp } = await import('./launcher')

it('keeps the confirmed account on save failure', async () => {
  const showError = vi.spyOn(useLauncher.getState(), 'showError').mockImplementation(() => {})
  selectAccount.mockRejectedValueOnce(new Error('disk'))
  await useLauncher.getState().selectAccount('B')
  expect(useLauncher.getState().accountId).toBe('A')
  expect(validateSelectedAccount).not.toHaveBeenCalled()
  expect(showError).toHaveBeenCalled()
  showError.mockRestore()
})

describe('verifyFiles', () => {
  beforeEach(() => {
    verifyFiles.mockReset()
    toastSuccess.mockReset()
    useLauncher.setState({ tasks: [], servers: [], serverId: null })
  })

  it('does not claim success when the backend did not run it', async () => {
    verifyFiles.mockResolvedValue(false)
    await useLauncher.getState().verifyFiles()
    expect(toastSuccess).not.toHaveBeenCalled()
    expect(useLauncher.getState().tasks[0].detail).not.toBe('Arquivos verificados')
  })

  it('says how many files the repair fixed', async () => {
    verifyFiles.mockImplementation(async (h) => {
      h.onProgress({ phase: 'download', percent: 50, files: 0 })
      h.onProgress({ phase: 'download', percent: 100, files: 2 })
      h.onProgress({ phase: 'java', percent: 100, files: 1 })
      return true
    })
    await useLauncher.getState().verifyFiles()
    expect(toastSuccess).toHaveBeenCalledWith('3 arquivos corrigidos', expect.anything())
    expect(useLauncher.getState().tasks[0].detail).toBe('3 arquivos corrigidos')
  })

  it('says everything is fine when nothing was downloaded', async () => {
    verifyFiles.mockResolvedValue(true)
    await useLauncher.getState().verifyFiles()
    expect(toastSuccess).toHaveBeenCalledWith('Tudo certo', expect.anything())
  })

  it('ignores a second click while one is running', async () => {
    let finish: (v: boolean) => void = () => {}
    verifyFiles.mockReturnValue(new Promise<boolean>((r) => (finish = r)))
    const first = useLauncher.getState().verifyFiles()
    await useLauncher.getState().verifyFiles()
    finish(true)
    await first
    expect(verifyFiles).toHaveBeenCalledTimes(1)
    expect(toastSuccess).toHaveBeenCalledTimes(1)
  })
})

describe('askForHelp', () => {
  it('copies the error with the launcher version and opens the Discord invite', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    vi.stubGlobal('navigator', { clipboard: { writeText } })
    helpLink.mockResolvedValue('https://discord.gg/x')
    await askForHelp('Erro ao abrir', 'Java não encontrado')
    expect(writeText).toHaveBeenCalledWith('Erro ao abrir: Java não encontrado (Oblyvium Launcher 6.0.0)')
    expect(openExternal).toHaveBeenCalledWith('https://discord.gg/x')
    vi.unstubAllGlobals()
  })

  it('hides the Windows user name from the copied error', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    vi.stubGlobal('navigator', { clipboard: { writeText } })
    helpLink.mockResolvedValue(null)
    await askForHelp('Erro', 'O arquivo baixado não confere: C:\\Users\\Fulano Silva\\AppData\\x.jar. Em /home/fulano/.x')
    expect(writeText).toHaveBeenCalledWith('Erro: O arquivo baixado não confere: C:\\Users\\~\\AppData\\x.jar. Em /home/~/.x (Oblyvium Launcher 6.0.0)')
    vi.unstubAllGlobals()
  })

  it('still copies when there is no invite', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    vi.stubGlobal('navigator', { clipboard: { writeText } })
    openExternal.mockReset()
    helpLink.mockResolvedValue(null)
    await askForHelp('a', 'b')
    expect(writeText).toHaveBeenCalled()
    expect(openExternal).not.toHaveBeenCalled()
    vi.unstubAllGlobals()
  })
})

describe('prefetchServer', () => {
  const MB = 1024 * 1024
  beforeEach(() => {
    prefetchServer.mockReset()
    useLauncher.setState({ tasks: [], servers: [{ id: 'rp', name: 'Oblyvium RP' } as never], serverId: 'rp' })
  })

  it('shows the download with its size and ends ready to play', async () => {
    let seen = ''
    prefetchServer.mockImplementation(async (_id: string, onProgress: (p: object) => void) => {
      onProgress({ phase: 'download', percent: 14, done: 120 * MB, total: 850 * MB, speed: 4.2 * MB })
      seen = useLauncher.getState().tasks[0].detail
      return true
    })
    await useLauncher.getState().prefetchServer()
    expect(prefetchServer).toHaveBeenCalledWith('rp', expect.any(Function))
    expect(seen).toBe('120 de 850 MB · 4,2 MB/s · 3 min')
    expect(useLauncher.getState().tasks[0]).toMatchObject({ status: 'done', detail: 'Pronto para jogar' })
  })

  it('adds no task when there was nothing to download', async () => {
    prefetchServer.mockResolvedValue(true)
    await useLauncher.getState().prefetchServer()
    expect(useLauncher.getState().tasks).toEqual([])
  })

  it('hands over to Play without an error', async () => {
    prefetchServer.mockImplementation(async (_id: string, onProgress: (p: object) => void) => {
      onProgress({ phase: 'download', percent: 10, done: MB, total: 10 * MB, speed: MB })
      return false
    })
    await useLauncher.getState().prefetchServer()
    expect(useLauncher.getState().tasks[0]).toMatchObject({ status: 'done', detail: 'Continua no Jogar' })
  })
})

describe('launchGame', () => {
  it('starts one launch when Play is clicked twice', async () => {
    let finish: (v: boolean) => void = () => {}
    launch.mockReturnValue(new Promise<boolean>((r) => (finish = r)))
    useLauncher.setState({ tasks: [], servers: [], serverId: 's', accountId: 'a' })
    const first = useLauncher.getState().launchGame()
    await useLauncher.getState().launchGame()
    finish(true)
    await first
    expect(launch).toHaveBeenCalledTimes(1)
  })

  it('closes the files task when the game stops before its first log line', async () => {
    launch.mockImplementation(async (h) => {
      h.onExit({ code: 1, started: false, crashReport: null, stoppedByPlayer: true })
      return true
    })
    useLauncher.setState({ launch: { ...useLauncher.getState().launch, state: 'idle' }, tasks: [], servers: [], games: {}, consoles: {}, serverId: 'x', accountId: 'a' })
    await useLauncher.getState().launchGame()
    expect(useLauncher.getState().tasks[0]).toMatchObject({ status: 'done', progress: 100 })
  })

  it('keeps each open game log apart, with the profile it opened with', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout'] })
    vi.stubGlobal('window', globalThis)
    const handlers: Record<string, { onLog: (l: { stream: 'stdout'; line: string }) => void; onStarted: () => void }> = {}
    launch.mockImplementation(async (h) => {
      handlers[useLauncher.getState().serverId!] = h
      h.onStarted()
      return true
    })
    const profile = (name: string) => [{ id: 'p', name, icon: 'x', isDefault: false }] as never
    useLauncher.setState({ launch: { ...useLauncher.getState().launch, state: 'idle' }, tasks: [], servers: [], games: {}, consoles: {}, accountId: 'a', serverId: 'a1', profileId: 'p', profiles: profile('Perfil A') })
    await useLauncher.getState().launchGame()
    useLauncher.setState({ serverId: 'b1', profiles: profile('Perfil B') })
    await useLauncher.getState().launchGame()
    handlers.a1.onLog({ stream: 'stdout', line: 'linha do A' })
    handlers.b1.onLog({ stream: 'stdout', line: 'linha do B' })
    vi.runAllTimers()
    vi.useRealTimers()
    vi.unstubAllGlobals()
    const { consoles } = useLauncher.getState()
    expect(consoles.a1.lines.map((l) => l.msg)).toEqual(['linha do A'])
    expect(consoles.b1.lines.map((l) => l.msg)).toEqual(['linha do B'])
    expect(consoles.a1.profile?.name).toBe('Perfil A')
  })
})

describe('modpack switch waiting for files', () => {
  beforeEach(() => {
    useLauncher.setState({ tasks: [], missing: null })
    useLauncher.setState({ refreshServers: () => {} })
  })

  it('marks the files dialog as a switch, not an install', async () => {
    switchModpack.mockResolvedValue([{ project: 'Fechado', fileName: 'f.jar', pageUrl: '', folder: 'mods', fingerprint: 1, hash: '' }])
    expect(await useLauncher.getState().switchModpack('a', 'Pack', 'v2')).toBe(false)
    expect(useLauncher.getState().missing?.switch).toBe(true)
  })

  it('shows which modpack is switching and clears its update mark at the end', async () => {
    let finish!: (files: never[]) => void
    switchModpack.mockReturnValue(new Promise((r) => (finish = r)))
    useLauncher.setState({ packUpdates: { a: '1.3.0' } })
    const running = useLauncher.getState().switchModpack('a', 'Pack', 'v2', '1.3.0')
    expect(useLauncher.getState().packSwitch).toMatchObject({ id: 'a', to: '1.3.0' })
    finish([])
    expect(await running).toBe(true)
    expect(useLauncher.getState().packSwitch).toBeNull()
    expect(useLauncher.getState().packUpdates).toEqual({})
  })

  it('counts each close so the page can reload what is missing', () => {
    const before = useLauncher.getState().missingClosed
    useLauncher.getState().openMissing({ id: 'a', title: 'Pack', files: [] })
    useLauncher.getState().closeMissing()
    expect(useLauncher.getState().missingClosed).toBe(before + 1)
  })
})

describe('reload with a game open', () => {
  it('brings the open game back with its earlier log and keeps the new lines coming', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout'] })
    vi.stubGlobal('window', globalThis)
    let handlers: { onLog: (l: { stream: 'stdout'; line: string }) => void } | null = null
    openGames.mockResolvedValue(['inst-0a1b2c3d'])
    reattachGame.mockImplementation(async (_target, h) => {
      handlers = h
      return { target: 'inst-0a1b2c3d', profileId: 'p', startedAtMs: 5, started: true, lines: [{ stream: 'stdout', line: 'antes do reload' }] }
    })
    useLauncher.setState({ games: {}, consoles: {} })
    await reattachGames(useLauncher.setState, useLauncher.getState)
    handlers!.onLog({ stream: 'stdout', line: 'depois do reload' })
    vi.runAllTimers()
    vi.useRealTimers()
    vi.unstubAllGlobals()
    const st = useLauncher.getState()
    expect(st.games).toEqual({ 'inst-0a1b2c3d': 5 })
    expect(st.launch.serverId).toBe('inst-0a1b2c3d')
    expect(st.consoles['inst-0a1b2c3d'].profile?.name).toBe('Perfil')
    expect(st.consoles['inst-0a1b2c3d'].lines.map((l) => l.msg)).toEqual(['antes do reload', 'depois do reload'])
  })

  it('does not bring back a game that closed while it was being picked up', async () => {
    openGames.mockResolvedValue(['inst-0a1b2c3d'])
    reattachGame.mockImplementation(async (_target, h) => {
      h.onExit({ code: 0, started: false, crashReport: null, stoppedByPlayer: true })
      return { target: 'inst-0a1b2c3d', profileId: null, startedAtMs: 5, started: true, lines: [] }
    })
    useLauncher.setState({ refreshInstances: async () => {}, games: {}, consoles: {}, launch: { ...useLauncher.getState().launch, state: 'idle', serverId: null } })
    await reattachGames(useLauncher.setState, useLauncher.getState)
    expect(useLauncher.getState().games).toEqual({})
    expect(useLauncher.getState().launch.state).toBe('idle')
  })

  it('focuses the game opened last', async () => {
    openGames.mockResolvedValue(['novo', 'velho'])
    reattachGame.mockImplementation(async (target) => ({ target, profileId: null, startedAtMs: target === 'novo' ? 20 : 10, started: true, lines: [] }))
    useLauncher.setState({ games: {}, consoles: {} })
    await reattachGames(useLauncher.setState, useLauncher.getState)
    expect(useLauncher.getState().launch.serverId).toBe('novo')
    expect(useLauncher.getState().games).toEqual({ novo: 20, velho: 10 })
  })

  it('waits for a launch that was still preparing and picks up its game', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout'] })
    preparingTarget.mockResolvedValueOnce('rp').mockResolvedValueOnce('rp')
    openGames.mockResolvedValueOnce([]).mockResolvedValue(['rp'])
    reattachGame.mockResolvedValue({ target: 'rp', profileId: null, startedAtMs: 7, started: false, lines: [] })
    useLauncher.setState({ games: {}, consoles: {} })
    const done = reattachGames(useLauncher.setState, useLauncher.getState)
    await vi.waitFor(() => expect(useLauncher.getState().launch).toMatchObject({ state: 'preparing', serverId: 'rp' }))
    await vi.runAllTimersAsync()
    await done
    vi.useRealTimers()
    expect(useLauncher.getState().games).toEqual({ rp: 7 })
    expect(useLauncher.getState().launch.state).toBe('running')
  })

  it('goes back to Play when that launch did not become a game', async () => {
    preparingTarget.mockResolvedValueOnce('rp')
    openGames.mockResolvedValue([])
    useLauncher.setState({ games: {}, consoles: {} })
    await reattachGames(useLauncher.setState, useLauncher.getState)
    expect(useLauncher.getState().launch.state).toBe('idle')
  })
})

describe('a refused modpack switch', () => {
  it('goes back to the real selection and does not launch the wrong one', async () => {
    launch.mockReset()
    selectServer.mockRejectedValue(new Error('apagado'))
    const refreshInstances = async () => void useLauncher.setState({ serverId: 'velho' })
    useLauncher.setState({ serverId: 'velho', profileId: 'p', accountId: 'a', games: {}, refreshInstances, launch: { ...useLauncher.getState().launch, state: 'idle' } })
    useLauncher.getState().selectServer('apagado')
    expect(useLauncher.getState().serverId).toBe('apagado')
    await useLauncher.getState().launchGame()
    expect(useLauncher.getState().serverId).toBe('velho')
    expect(launch).not.toHaveBeenCalled()
  })
})

it('restores an update without silently installing it again', async () => {
  openGames.mockResolvedValue([])
  vi.stubGlobal('window', { setInterval: vi.fn() })
  try {
    await useLauncher.getState().start()
  } finally {
    vi.unstubAllGlobals()
  }
  const receive = onUpdate.mock.calls[0][0]
  receive({ kind: 'ready', version: '6.1', restored: true })
  expect(useLauncher.getState().update).toEqual({ state: 'ready', version: '6.1' })
  expect(installUpdate).not.toHaveBeenCalled()
  receive({ kind: 'ready', version: '6.1', restored: false })
  expect(installUpdate).toHaveBeenCalledTimes(1)
})
