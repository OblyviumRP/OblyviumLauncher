import { Dialog as DialogPrimitive } from 'radix-ui'
import { ExternalLink, LoaderCircle } from 'lucide-react'
import { useEffect, useState } from 'react'
import { toast } from 'sonner'
import { backend, type MissingFile } from '@/backend'
import { Button } from '@/components/ui/button'
import { DialogContent } from '@/components/ui/dialog'
import { t } from '@/i18n'
import { useLauncher } from '@/store/launcher'

/** "Faltam N arquivos": o jogador baixa no navegador e o launcher acha cada um na pasta Downloads (como no Prism). */
export function MissingFilesDialog() {
  const missing = useLauncher((s) => s.missing)
  const close = useLauncher((s) => s.closeMissing)
  const refreshServers = useLauncher((s) => s.refreshServers)
  const showError = useLauncher((s) => s.showError)
  const [files, setFiles] = useState<MissingFile[]>([])

  const open = useLauncher((s) => s.openMissing)

  useEffect(() => setFiles(missing?.files ?? []), [missing])

  // Launcher fechado com a tela aberta: o modpack ficou escondido esperando os downloads; retoma na abertura.
  useEffect(() => {
    void backend()
      .pendingModpacks()
      .then(async (list) => {
        const first = list[0]
        if (!first) return
        const files = await backend().modpackMissing(first.id)
        if (files.length > 0) open({ id: first.id, title: first.title, files })
      })
  }, [open])

  useEffect(() => {
    if (!missing) return
    let stop = false
    let timer = 0
    let warned = false
    // Uma conferência por vez: a próxima só começa 2 s depois de a anterior terminar.
    const tick = async () => {
      try {
        const left = await backend().takeDownloads(missing.id)
        if (stop) return
        setFiles(left)
        if (left.length === 0) {
          close()
          refreshServers()
          if (missing.switch) toast.success(t('Versão trocada'))
          else toast.success(t('{title} instalado', { title: missing.title }), { description: t('O modpack apareceu na barra lateral.') })
          return
        }
      } catch (err) {
        if (stop) return
        // Mostra uma vez e continua tentando: a pasta pode voltar a ficar acessível.
        if (!warned) showError(err)
        warned = true
      }
      timer = window.setTimeout(() => void tick(), 2000)
    }
    timer = window.setTimeout(() => void tick(), 2000)
    return () => {
      stop = true
      window.clearTimeout(timer)
    }
  }, [missing, close, refreshServers, showError])

  const cancel = async () => {
    if (missing) await backend().cancelModpack(missing.id).catch(showError)
    close()
    refreshServers()
  }

  // Esc e o X só fecham: o modpack continua pendente e a tela volta na próxima abertura. Apagar é só no Cancelar.
  return (
    <DialogPrimitive.Root open={missing != null} onOpenChange={(o) => !o && close()}>
      {missing && (
        <DialogContent
          title={t('Faltam {n} arquivos', { n: files.length })}
          description={t('O autor destes arquivos não libera o download por launchers. Baixe cada um no navegador; o launcher acha na pasta Downloads e continua sozinho.')}
        >
          <ul className="flex max-h-[50vh] flex-col gap-1 overflow-y-auto">
            {files.map((f) => (
              <li key={f.fingerprint} className="flex items-center gap-3 rounded-md border border-border px-3 py-2">
                <span className="flex min-w-0 flex-1 flex-col">
                  <span className="truncate text-sm font-medium">{f.project}</span>
                  <span className="truncate font-mono text-xs text-muted-foreground">{f.fileName}</span>
                </span>
                <Button variant="secondary" size="sm" onClick={() => backend().openExternal(f.pageUrl)}>
                  <ExternalLink /> {t('Abrir página')}
                </Button>
              </li>
            ))}
          </ul>
          <div className="flex items-center justify-between gap-2">
            <span className="flex items-center gap-2 text-xs text-muted-foreground">
              <LoaderCircle className="size-3.5 animate-spin" aria-hidden /> {t('Procurando na pasta Downloads…')}
            </span>
            <Button variant="secondary" onClick={() => void cancel()}>
              {t('Cancelar')}
            </Button>
          </div>
        </DialogContent>
      )}
    </DialogPrimitive.Root>
  )
}
