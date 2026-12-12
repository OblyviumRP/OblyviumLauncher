import { t, tn } from '@/i18n'

/** Tempo de jogo de um modpack (`playTimeMs`): "Nunca jogado", "45 min jogados", "12 h 30 min jogadas". */
export function playTimeLabel(ms: number): string {
  if (!(ms > 0)) return t('Nunca jogado')
  const minutes = Math.max(1, Math.round(ms / 60_000))
  const h = Math.floor(minutes / 60)
  const m = minutes % 60
  if (h === 0) return tn(m, '{n} min jogado', '{n} min jogados')
  return m === 0 ? tn(h, '{n} h jogada', '{n} h jogadas') : tn(h, '{n} h {m} min jogada', '{n} h {m} min jogadas', { m })
}

/** Último jogo em dias de calendário: "hoje", "ontem", "há N dias". `null` sem data legível. */
export function lastPlayedLabel(iso: string | null, now: Date): string | null {
  const at = iso ? new Date(iso) : null
  if (!at || Number.isNaN(at.getTime())) return null
  const day = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime()
  const days = Math.round((day(now) - day(at)) / 86_400_000)
  if (days <= 0) return t('último jogo hoje')
  if (days === 1) return t('último jogo ontem')
  return t('último jogo há {n} dias', { n: days })
}
