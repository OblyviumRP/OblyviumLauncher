import { beforeEach, describe, expect, it, vi } from 'vitest'

const { verifyFiles, toastSuccess } = vi.hoisted(() => ({ verifyFiles: vi.fn(), toastSuccess: vi.fn() }))

vi.mock('sonner', () => ({ toast: Object.assign(vi.fn(), { success: toastSuccess, error: vi.fn(), warning: vi.fn() }) }))
vi.mock('@/backend', () => ({
  UserError: class extends Error {},
  backend: () => ({ verifyFiles }),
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
