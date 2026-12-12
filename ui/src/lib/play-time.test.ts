import { describe, expect, it } from 'vitest'
import { lastPlayedLabel, playTimeLabel } from './play-time'

describe('playTimeLabel', () => {
  it('formats zero as never played', () => expect(playTimeLabel(0)).toBe('Nunca jogado'))
  it('rounds under a minute up to 1 min', () => expect(playTimeLabel(20_000)).toBe('1 min jogado'))
  it('shows minutes', () => expect(playTimeLabel(45 * 60_000)).toBe('45 min jogados'))
  it('shows hours and minutes', () => expect(playTimeLabel((12 * 60 + 30) * 60_000)).toBe('12 h 30 min jogadas'))
  it('drops zero minutes', () => expect(playTimeLabel(3 * 3_600_000)).toBe('3 h jogadas'))
})

describe('lastPlayedLabel', () => {
  const now = new Date('2026-12-12T12:00:00Z')
  it('is null without a date', () => expect(lastPlayedLabel(null, now)).toBeNull())
  it('is null with an unreadable date', () => expect(lastPlayedLabel('lixo', now)).toBeNull())
  it('says today', () => expect(lastPlayedLabel('2026-12-12T08:00:00Z', now)).toBe('último jogo hoje'))
  it('says yesterday', () => expect(lastPlayedLabel('2026-12-11T08:00:00Z', now)).toBe('último jogo ontem'))
  it('says days ago', () => expect(lastPlayedLabel('2026-12-10T12:00:00Z', now)).toBe('último jogo há 2 dias'))
})
