import type { PerformancePreset } from '@/backend'
import { t } from '@/i18n'
import { cn } from '@/lib/utils'

const PRESETS: { id: PerformancePreset; label: string; detail: string }[] = [
  { id: 'light', label: 'Leve', detail: '3 GB' },
  { id: 'balanced', label: 'Equilibrado', detail: '4 GB' },
  { id: 'high', label: 'Alto', detail: '6 GB' },
  { id: 'custom', label: 'Personalizado', detail: '' },
]

export const presetLabel = (id: PerformancePreset) => t(PRESETS.find((p) => p.id === id)!.label)

/** Leve, Equilibrado, Alto ou Personalizado, com a sugestão para este PC embaixo. */
export function PresetPicker({ value, suggested, systemGb, onPick, disabled }: { value: PerformancePreset; suggested: PerformancePreset; systemGb: number; onPick: (id: PerformancePreset) => void; disabled?: boolean }) {
  return (
    <div className="flex flex-col gap-2">
      <div role="radiogroup" aria-label={t('Predefinição de desempenho')} className="grid grid-cols-2 gap-1 rounded-md border border-border bg-sidebar p-1 sm:grid-cols-4">
        {PRESETS.map((p) => {
          const on = p.id === value
          return (
            <button
              key={p.id}
              type="button"
              role="radio"
              aria-checked={on}
              disabled={disabled}
              onClick={() => !on && onPick(p.id)}
              className={cn(
                'flex min-h-11 cursor-pointer flex-col items-center justify-center rounded-sm px-2 text-sm font-medium transition-colors disabled:cursor-not-allowed disabled:opacity-50',
                on ? 'bg-primary-fill text-white' : 'text-muted-foreground hover:bg-accent hover:text-foreground',
              )}
            >
              {t(p.label)}
              <span className={cn('font-mono text-2xs', on ? 'text-white/80' : 'text-muted-2')}>{p.id === 'custom' ? t('à mão') : p.detail}</span>
            </button>
          )
        })}
      </div>
      {suggested !== 'custom' && (
        <span className="text-xs text-muted-foreground">{t('Sugerido para este PC ({gb} GB): {preset}', { gb: systemGb, preset: presetLabel(suggested) })}</span>
      )}
    </div>
  )
}
