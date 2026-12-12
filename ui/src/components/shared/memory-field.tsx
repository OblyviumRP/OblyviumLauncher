import { useState } from 'react'
import { backend } from '@/backend'
import { Checkbox } from '@/components/ui/checkbox'
import { Slider } from '@/components/ui/slider'
import { t } from '@/i18n'

/** A memória própria de um modpack (a página do modpack e as configurações rápidas usam o mesmo controle). */
export function useMemoryField(ramMb: number | null) {
  const g = backend().gameSettings()
  const [custom, setCustom] = useState(ramMb != null)
  const [gb, setGb] = useState((ramMb ?? g.maxRamGB * 1024) / 1024)
  const maxGb = Math.max(1, Math.floor(g.systemRamGB))

  const field = (
    <>
      <label className="flex items-center gap-2 text-sm">
        <Checkbox checked={custom} onCheckedChange={(v) => setCustom(v === true)} />
        {t('Memória própria (senão usa a das configurações do jogo)')}
      </label>
      {custom && (
        <div className="flex items-center gap-3">
          <Slider aria-label={t('Memória')} min={1} max={maxGb} step={0.5} value={[gb]} onValueChange={(v) => setGb(v[0])} />
          <span className="w-16 shrink-0 text-right font-mono text-sm">{gb.toString().replace('.', ',')} GB</span>
        </div>
      )}
    </>
  )
  return { ramMb: custom ? Math.round(gb * 1024) : null, field }
}
