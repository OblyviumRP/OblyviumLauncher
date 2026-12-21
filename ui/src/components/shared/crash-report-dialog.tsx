import { useState } from 'react'
import { useNavigate } from 'react-router'
import { Dialog as DialogPrimitive } from 'radix-ui'
import { backend, type CrashDraft } from '@/backend'
import { Button } from '@/components/ui/button'
import { DialogContent } from '@/components/ui/dialog'
import { t } from '@/i18n'
import { lightServer, useLauncher } from '@/store/launcher'

function size(chars: number) {
  return chars >= 1024 ? `${Math.round(chars / 1024)} KB` : `${chars} B`
}

/** O que fazer em cada causa provável, e para onde o botão leva. */
const CAUSES: Record<NonNullable<CrashDraft['cause']>, { hint: string; action?: { label: string; to: string } }> = {
  memory: { hint: 'Faltou memória para o jogo. Feche programas pesados ou ajuste a memória do jogo nas configurações.', action: { label: 'Abrir configurações', to: '/configuracoes' } },
  java: { hint: 'Este Minecraft precisa de outro Java. Nas configurações, deixe o launcher escolher o Java sozinho.', action: { label: 'Abrir configurações', to: '/configuracoes' } },
  missingMod: { hint: 'Um mod precisa de outro que não está instalado. O log mostra qual falta; adicione ele em Mods.', action: { label: 'Ver o log', to: '/console' } },
  driver: { hint: 'O driver da placa de vídeo derrubou o jogo. Atualize o driver no site da NVIDIA, AMD ou Intel.' },
}

function CauseHint({ cause, onGo }: { cause: NonNullable<CrashDraft['cause']>; onGo: (to: string) => void }) {
  const c = CAUSES[cause]
  return (
    <div className="flex items-center justify-between gap-3 rounded-sm border border-warning-fg/40 bg-sidebar p-2.5 text-sm">
      <span>
        <span className="font-semibold">{t('Causa provável:')}</span> {t(c.hint)}
      </span>
      {c.action && (
        <Button variant="secondary" onClick={() => onGo(c.action!.to)}>
          {t(c.action.label)}
        </Button>
      )}
    </div>
  )
}

export function CrashReportDialog() {
  const crash = useLauncher((s) => s.crash)
  const close = useLauncher((s) => s.closeCrash)
  const send = useLauncher((s) => s.sendCrash)
  const servers = useLauncher((s) => s.servers)
  const selectServer = useLauncher((s) => s.selectServer)
  const [description, setDescription] = useState('')
  const [sending, setSending] = useState(false)
  const navigate = useNavigate()
  const go = (to: string) => {
    close()
    navigate(to)
  }

  async function submit() {
    setSending(true)
    const ok = await send(description.trim())
    setSending(false)
    if (ok) setDescription('')
  }

  const leve = lightServer(servers)
  const drops = crash?.drops ?? []
  const update = crash?.update
  const failure = crash?.failure
  const suggestLeve = crash != null && !crash.manual && update == null && failure == null && drops.length === 0 && leve != null && !crash.serverId.toLowerCase().includes('leve')

  if (crash?.kick != null) {
    const textures = /precisa das texturas/i.test(crash.kick)
    return (
      <DialogPrimitive.Root open onOpenChange={(open) => !open && close()}>
        <DialogContent className="max-w-xl" title={t('O servidor te desconectou')} description={t('A sua conexão não caiu: o servidor encerrou a partida e disse o motivo.')}>
          <p className="rounded-sm border border-border-2 bg-sidebar p-2.5 font-mono text-xs">{crash.kick}</p>
          {textures && !crash.kickHelp && <p className="text-sm">{t('Quando o jogo perguntar sobre o pacote de texturas do servidor, clique em Sim. Sem ele não dá para jogar.')}</p>}
          {crash.kickHelp && <p className="text-sm">{crash.kickHelp.text}</p>}
          <div className="flex justify-end gap-2">
            {crash.kickHelp?.url && (
              <Button variant="secondary" onClick={() => backend().openExternal(crash.kickHelp!.url!)}>
                {crash.kickHelp.label ?? t('Abrir')}
              </Button>
            )}
            <Button onClick={close} autoFocus>
              {t('Entendi')}
            </Button>
          </div>
        </DialogContent>
      </DialogPrimitive.Root>
    )
  }

  // Modpack do jogador: sem relatório para a staff, só a causa provável.
  if (crash?.cause && crash.files.length === 0) {
    return (
      <DialogPrimitive.Root open onOpenChange={(open) => !open && close()}>
        <DialogContent className="max-w-xl" title={t('O jogo fechou com erro')} description={t('Pelo log, dá para ver o que aconteceu.')}>
          <CauseHint cause={crash.cause} onGo={go} />
          <div className="flex justify-end">
            <Button onClick={close} autoFocus>
              {t('Entendi')}
            </Button>
          </div>
        </DialogContent>
      </DialogPrimitive.Root>
    )
  }

  return (
    <DialogPrimitive.Root open={crash != null} onOpenChange={(open) => !open && !sending && close()}>
      {crash && (
        <DialogContent
          className="max-w-xl"
          title={update ? t('A atualização do launcher falhou') : failure ? t('O jogo não abriu') : crash.manual ? t('Enviar relatório para a staff') : drops.length ? t('Você caiu do servidor') : t('O jogo fechou com erro')}
          description={
            update
              ? t('A atualização da {from} para a {to} não terminou direito. Quer enviar o log da atualização para a staff? Nada sai do seu computador sem você clicar em Enviar.', { from: update.from, to: update.to })
              : failure
              ? t('{title}: {message}. Quer enviar o erro para a staff? Nada sai do seu computador sem você clicar em Enviar.', { title: failure.title, message: failure.message.replace(/[.\s]+$/, '') })
              : crash.manual
              ? t('Vai o log da última vez que o jogo abriu. Nada sai do seu computador sem você clicar em Enviar.')
              : drops.length
                ? t('A conexão caiu durante a partida. Quer enviar um relatório para a staff? Nada sai do seu computador sem você clicar em Enviar.')
                : t('Quer enviar um relatório para a staff? Nada sai do seu computador sem você clicar em Enviar.')
          }
        >
          {drops.length > 0 && (
            <ul className="flex flex-col gap-0.5 rounded-sm border border-border-2 bg-sidebar p-2.5 font-mono text-xs">
              {drops.map((d, i) => (
                <li key={i}>{d}</li>
              ))}
            </ul>
          )}
          {crash.cause && <CauseHint cause={crash.cause} onGo={go} />}
          {suggestLeve && crash.cause !== 'missingMod' && (
            <div className="flex items-center justify-between gap-3 rounded-sm border border-border-2 bg-sidebar p-2.5 text-sm">
              <span>{t('Se o jogo fecha sempre, o seu PC pode não aguentar este modpack. O {leve} pesa menos e costuma abrir onde os outros fecham.', { leve: leve.name })}</span>
              <Button variant="secondary" disabled={sending} onClick={() => selectServer(leve.id)}>
                {t('Trocar para o {leve}', { leve: leve.name })}
              </Button>
            </div>
          )}
          <label className="flex flex-col gap-1.5 text-sm">
            <span>{update ? t('O que aconteceu depois que você clicou em atualizar?') : failure ? t('O que você fez antes de clicar em Jogar?') : crash.manual ? t('O que aconteceu?') : drops.length ? t('O que você estava fazendo quando caiu?') : t('O que você estava fazendo quando fechou?')}</span>
            <textarea
              value={description}
              maxLength={2000}
              rows={3}
              onChange={(e) => setDescription(e.target.value)}
              placeholder={t('Ex.: entrei no servidor e abri o inventário')}
              className="resize-none rounded-sm border border-input bg-input-fill px-2.5 py-2 text-sm text-foreground outline-none placeholder:text-muted-2 focus-visible:border-ring"
            />
          </label>
          <div className="flex flex-col gap-1.5 text-sm">
            <span className="text-muted-foreground">{t('O que vai junto:')}</span>
            <ul className="flex flex-col gap-1 text-xs">
              {crash.files.map((f) => (
                <li key={f.name}>
                  <details>
                    <summary className="cursor-pointer font-mono">
                      {f.name} <span className="text-muted-2">({size(f.content.length)})</span>
                    </summary>
                    <pre className="mt-1 max-h-48 overflow-auto rounded border border-border-2 bg-sidebar p-2 font-mono text-[11px] leading-snug">{f.content}</pre>
                  </details>
                </li>
              ))}
              <li>
                {t('Sistema: {os} · Java {java} · RAM {max} MB de {total} MB', {
                  os: crash.system.os,
                  java: crash.system.java,
                  max: crash.system.maxRamMb,
                  total: crash.system.totalRamMb,
                })}
              </li>
              <li>
                {t('Placa de vídeo: {gpus}', {
                  gpus: crash.system.gpus.length ? crash.system.gpus.map((g) => `${g.name} (driver ${g.driver || '?'})`).join(', ') : t('não identificada'),
                })}
              </li>
              <li>{update ? t('Versão do launcher e seu nick') : failure ? t('Modpack {pack}, versão do launcher e seu nick', { pack: crash.serverId }) : t('Modpack {pack}, {n} mods, código de saída {code}, versão do launcher e seu nick', { pack: crash.serverId, n: crash.system.mods.length, code: crash.code })}</li>
            </ul>
          </div>
          <div className="flex justify-end gap-2">
            <Button variant="secondary" disabled={sending} onClick={close}>
              {t('Não enviar')}
            </Button>
            <Button onClick={submit} disabled={sending} autoFocus>
              {sending ? t('Enviando…') : t('Enviar')}
            </Button>
          </div>
        </DialogContent>
      )}
    </DialogPrimitive.Root>
  )
}
