import type { LaunchProgress } from '@/backend/types'
import { locale, t } from '@/i18n'

const MB = 1024 * 1024

/** "120 de 850 MB · 4,2 MB/s · 3 min" de um aviso de download; `null` quando o aviso não traz bytes. */
export function downloadDetail(p: LaunchProgress): string | null {
  if (p.phase === 'verify' || !p.total || p.done == null) return null
  const mb = (n: number, digits = 0) => (n / MB).toLocaleString(locale(), { maximumFractionDigits: digits })
  const parts = [t('{done} de {total} MB', { done: mb(p.done), total: mb(p.total) })]
  if (p.speed) {
    const minutes = Math.round((p.total - p.done) / p.speed / 60)
    parts.push(`${mb(p.speed, 1)} MB/s`, minutes < 1 ? t('menos de 1 min') : t('{n} min', { n: minutes }))
  }
  return parts.join(' · ')
}
