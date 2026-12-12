import { beforeEach, describe, expect, it, vi } from 'vitest'

const { verifyFiles, toastSuccess, launch } = vi.hoisted(() => ({ verifyFiles: vi.fn(), toastSuccess: vi.fn(), launch: vi.fn() }))

vi.mock('sonner', () => ({ toast: Object.assign(vi.fn(), { success: toastSuccess, error: vi.fn(), warning: vi.fn() }) }))
vi.mock('@/backend', () => ({
  UserError: class extends Error {},
  backend: () => ({ verifyFiles, launch, checkForUpdateNow: async () => 'none', vulkanProblem: async () => false, memoryWarning: async () => null }),
}))

const { useLauncher } = await import('./launcher')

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
})
