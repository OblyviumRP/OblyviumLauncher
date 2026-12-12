import { Share2 } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'
import { backend } from '@/backend'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { Dialog, DialogContent } from '@/components/ui/dialog'
import { t } from '@/i18n'
import { useLauncher } from '@/store/launcher'

/** Manda o log ao mclo.gs; na primeira vez avisa que o site é público. O link vai para a área de transferência. */
export function ShareLogButton({ text }: { text: () => string }) {
  const showError = useLauncher((s) => s.showError)
  const [asking, setAsking] = useState(false)
  const [dontAsk, setDontAsk] = useState(false)
  const [sending, setSending] = useState(false)

  const send = async () => {
    setAsking(false)
    if (dontAsk) backend().setLauncherSetting('shareLogWarned', true)
    setSending(true)
    try {
      const url = await backend().shareLog(text())
      void navigator.clipboard.writeText(url)
      toast.success(t('Link do log copiado'), { description: url, action: { label: t('Abrir'), onClick: () => backend().openExternal(url) } })
    } catch (err) {
      showError(err)
    } finally {
      setSending(false)
    }
  }

  return (
    <>
      <Button variant="secondary" disabled={sending} onClick={() => (backend().launcherSettings().shareLogWarned ? void send() : setAsking(true))}>
        <Share2 /> {sending ? t('Enviando…') : t('Compartilhar log')}
      </Button>
      <Dialog open={asking} onOpenChange={setAsking}>
        <DialogContent title={t('Compartilhar log')} description={t('O log vai para o mclo.gs, um site público. Seu nick fica visível.')}>
          <label className="flex items-center gap-2 text-sm text-muted-foreground">
            <Checkbox checked={dontAsk} onCheckedChange={(v) => setDontAsk(v === true)} /> {t('Não perguntar de novo')}
          </label>
          <div className="flex justify-end gap-2">
            <Button variant="secondary" onClick={() => setAsking(false)}>
              {t('Cancelar')}
            </Button>
            <Button onClick={() => void send()} autoFocus>
              {t('Enviar')}
            </Button>
          </div>
        </DialogContent>
      </Dialog>
    </>
  )
}
