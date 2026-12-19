import { describe, expect, it } from 'vitest'
import { downloadDetail } from './download-detail'

const MB = 1024 * 1024

describe('downloadDetail', () => {
  it('shows megabytes, speed and time left', () =>
    expect(downloadDetail({ phase: 'download', percent: 14, done: 120 * MB, total: 850 * MB, speed: 4.2 * MB })).toBe('120 de 850 MB · 4,2 MB/s · 3 min'))
  it('says under a minute when almost done', () =>
    expect(downloadDetail({ phase: 'download', percent: 99, done: 840 * MB, total: 850 * MB, speed: 4 * MB })).toBe('840 de 850 MB · 4 MB/s · menos de 1 min'))
  it('leaves the time out while the speed is still unknown', () =>
    expect(downloadDetail({ phase: 'download', percent: 0, done: 0, total: 850 * MB, speed: 0 })).toBe('0 de 850 MB'))
  it('is null without byte counts (verify, older backends)', () => {
    expect(downloadDetail({ phase: 'download', percent: 50 })).toBeNull()
    expect(downloadDetail({ phase: 'verify', percent: 50, done: 1, total: 2, speed: 1 })).toBeNull()
  })
})
