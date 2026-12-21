import { ArrowLeft, ExternalLink, Loader2 } from 'lucide-react'
import { AnimatePresence, motion } from 'motion/react'
import { useEffect, useState } from 'react'
import { useNavigate, useSearchParams } from 'react-router'
import { toast } from 'sonner'
import { backend, UserError } from '@/backend'
import { OblyviumMark } from '@/components/shared/oblyvium-mark'
import { PixelScene } from '@/components/shared/pixel-scene'
import { artNotice, ServerIcon } from '@/components/shared/server-art'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { LANGS, t, type Lang } from '@/i18n'
import { useLang } from '@/i18n/store'
import { cn } from '@/lib/utils'
import { lightServer, useLauncher } from '@/store/launcher'

function MicrosoftLogo() {
  return (
    <svg viewBox="0 0 24 24" className="size-4" aria-hidden>
      <rect x="2" y="2" width="9.5" height="9.5" fill="#f25022" />
      <rect x="12.5" y="2" width="9.5" height="9.5" fill="#7fba00" />
      <rect x="2" y="12.5" width="9.5" height="9.5" fill="#00a4ef" />
      <rect x="12.5" y="12.5" width="9.5" height="9.5" fill="#ffb900" />
    </svg>
  )
}

/** O que fazer em cada recusa da Microsoft: o link certo; sem link, só jogar offline. */
const LOGIN_FIX: Record<string, { label: string; url: string }> = {
  noProfile: { label: 'Criar o perfil no Minecraft.net', url: 'https://www.minecraft.net/msaprofile/mygames/editprofile' },
  noXboxAccount: { label: 'Criar o perfil Xbox', url: 'https://account.xbox.com/' },
  under18: { label: 'Abrir a Família Microsoft', url: 'https://account.microsoft.com/family' },
}

export function OnboardingPage() {
  const [params] = useSearchParams()
  const adding = params.get('adicionar') === '1'
  const hasAccount = useLauncher((s) => s.accounts.length > 0)
  const servers = useLauncher((s) => s.servers)
  const serverId = useLauncher((s) => s.serverId)
  const selectServer = useLauncher((s) => s.selectServer)
  const prefetchServer = useLauncher((s) => s.prefetchServer)
  const refreshAccounts = useLauncher((s) => s.refreshAccounts)
  const showError = useLauncher((s) => s.showError)
  const navigate = useNavigate()

  const [step, setStep] = useState<'conta' | 'offline' | 'servidor'>('conta')
  const [noVulkan, setNoVulkan] = useState(false)
  // A memória do jogo vale para todos os servidores: PC abaixo do recomendado também leva ao leve.
  const [ram] = useState(() => backend().gameSettings())
  const lowRam = ram.systemRamGB > 0 && ram.systemRamGB < ram.ramRecommendedGB
  const light = noVulkan || lowRam ? lightServer(servers) : undefined

  // Uma checagem ao chegar na escolha: sem Vulkan, o servidor leve vem marcado no lugar de um Vulkan.
  useEffect(() => {
    const vulkan = servers.find((x) => x.group === 'Vulkan')
    if (step !== 'servidor' || !vulkan) return
    let live = true
    backend()
      .vulkanProblem(vulkan.id)
      .then((bad) => {
        if (!live || !bad) return
        setNoVulkan(true)
        const s = useLauncher.getState()
        const leve = lightServer(s.servers)
        if (leve && s.servers.find((x) => x.id === s.serverId)?.group === 'Vulkan') selectServer(leve.id)
      })
      .catch(() => undefined)
    return () => {
      live = false
    }
  }, [step, servers, selectServer])
  const [busy, setBusy] = useState(false)
  const [loginError, setLoginError] = useState<UserError | null>(null)
  const [name, setName] = useState('')
  const nameOk = /^[a-zA-Z0-9_]{3,16}$/.test(name)

  const done = (accName: string) => {
    refreshAccounts()
    toast.success(t('Bem-vindo, {name}', { name: accName }))
    if (adding || servers.length <= 1) navigate('/', { replace: true })
    else setStep('servidor')
  }

  const microsoft = async () => {
    setBusy(true)
    setLoginError(null)
    try {
      const acc = await backend().loginMicrosoft()
      if (acc) done(acc.name)
    } catch (err) {
      // A recusa da Microsoft fica na tela com o que fazer; o resto (rede, janela) segue no aviso.
      if (err instanceof UserError && err.code) setLoginError(err)
      else showError(err, t('Não foi possível entrar com a Microsoft'))
    } finally {
      setBusy(false)
    }
  }

  const offline = async (e: React.FormEvent) => {
    e.preventDefault()
    if (!nameOk) return
    setBusy(true)
    try {
      const acc = await backend().loginOffline(name)
      done(acc.name)
    } catch (err) {
      showError(err, t('Não foi possível criar a conta'))
    } finally {
      setBusy(false)
    }
  }

  const steps = adding ? [t('Conta')] : [t('Conta'), t('Servidor')]
  const lang = useLang((s) => s.lang)
  const changeLang = useLang((s) => s.change)
  const index = step === 'servidor' ? 1 : 0

  return (
    <div className="relative grid h-full place-items-center overflow-hidden p-4">
      <div className="absolute inset-0 -z-10 opacity-60">
        <PixelScene scene="arcane" twinkle />
      </div>
      <div className="absolute inset-0 -z-10 bg-overlay" aria-hidden />

      <motion.section
        initial={{ opacity: 0, y: 16, scale: 0.98 }}
        animate={{ opacity: 1, y: 0, scale: 1 }}
        transition={{ type: 'spring', stiffness: 220, damping: 24 }}
        aria-label={adding ? t('Adicionar conta') : t('Primeiro acesso')}
        className="flex w-full max-w-md flex-col gap-6 overflow-hidden rounded-lg border border-border-2 bg-card p-7 shadow-dialog"
      >
        <div className="flex flex-col items-center gap-3 text-center">
          <motion.span initial={{ rotate: -10, scale: 0.8 }} animate={{ rotate: 0, scale: 1 }} transition={{ type: 'spring', stiffness: 200, damping: 12 }}>
            <OblyviumMark className="size-14 text-primary-light" />
          </motion.span>
          <span className="font-minecraft text-sm tracking-wide">OBLYVIUM</span>
          {!adding && (
            <div role="radiogroup" aria-label={t('Idioma')} className="flex gap-1">
              {LANGS.map((l) => (
                <button
                  key={l.id}
                  type="button"
                  role="radio"
                  aria-checked={lang === l.id}
                  onClick={() => changeLang(l.id as Lang)}
                  className={cn('cursor-pointer rounded-sm px-2 py-0.5 text-2xs transition-colors', lang === l.id ? 'bg-primary-soft text-primary-fg' : 'text-muted-foreground hover:text-foreground')}
                >
                  {l.label}
                </button>
              ))}
            </div>
          )}
        </div>

        {steps.length > 1 && (
          <ol aria-label={t('Etapas')} className="grid grid-cols-2 gap-2">
            {steps.map((s, i) => (
              <li key={s} className={cn('flex flex-col gap-1.5 text-xs', i === index ? 'text-foreground' : 'text-muted-foreground')} aria-current={i === index ? 'step' : undefined}>
                <span className="h-1 overflow-hidden rounded-full bg-accent">
                  <motion.span className="block h-full bg-primary" initial={false} animate={{ width: i <= index ? '100%' : '0%' }} transition={{ duration: 0.4 }} />
                </span>
                {i + 1}. {s}
              </li>
            ))}
          </ol>
        )}

        <AnimatePresence mode="wait" initial={false}>
          <motion.div
            key={step}
            initial={{ opacity: 0, x: 24 }}
            animate={{ opacity: 1, x: 0 }}
            exit={{ opacity: 0, x: -24 }}
            transition={{ duration: 0.22, ease: [0.2, 0.8, 0.2, 1] }}
            className="flex flex-col gap-3"
          >
            {step === 'conta' && (
              <>
                <h1 className="text-lg font-semibold">{adding ? t('Adicionar conta') : t('Entre na sua conta')}</h1>
                <p className="text-sm text-muted-foreground">{t('Use a conta Microsoft que tem o Minecraft: Java Edition. A senha é digitada na janela da Microsoft, nunca aqui.')}</p>
                {loginError && (
                  <div role="alert" className="flex flex-col gap-2 rounded-md border border-danger-line bg-danger-soft p-3 text-sm">
                    <span className="font-semibold">{loginError.title}</span>
                    <span className="text-muted-foreground">{loginError.message}</span>
                    {loginError.code && LOGIN_FIX[loginError.code] && (
                      <Button size="sm" variant="secondary" className="self-start" onClick={() => backend().openExternal(LOGIN_FIX[loginError.code!].url)}>
                        {t(LOGIN_FIX[loginError.code].label)} <ExternalLink />
                      </Button>
                    )}
                    <span className="text-xs text-muted-foreground">{t('Enquanto isso, dá para entrar com Jogar offline nos servidores que aceitam.')}</span>
                  </div>
                )}
                <Button size="xl" onClick={microsoft} disabled={busy}>
                  {busy ? <Loader2 className="animate-spin" /> : <MicrosoftLogo />} {busy ? t('Aguardando a Microsoft…') : t('Entrar com Microsoft')}
                </Button>
                <Button size="lg" variant="secondary" onClick={() => setStep('offline')} disabled={busy}>
                  {t('Jogar offline')}
                </Button>
                {adding && hasAccount && (
                  <Button variant="ghost" onClick={() => navigate(-1)}>
                    {t('Cancelar')}
                  </Button>
                )}
              </>
            )}
            {step === 'offline' && (
              <form onSubmit={offline} className="flex flex-col gap-3">
                <h1 className="text-lg font-semibold">{t('Conta offline')}</h1>
                <p className="text-sm text-muted-foreground">{t('Sem login da Microsoft. Funciona só em servidores que aceitam contas offline, e não dá para trocar a skin.')}</p>
                <label className="flex flex-col gap-1.5 text-sm">
                  {t('Nome no jogo')}
                  <Input value={name} onChange={(e) => setName(e.target.value)} autoFocus maxLength={16} placeholder="Steve" aria-invalid={name !== '' && !nameOk} />
                  <span className={cn('text-xs', name !== '' && !nameOk ? 'text-danger-fg' : 'text-muted-foreground')}>{t('De 3 a 16 letras, números ou _.')}</span>
                </label>
                <div className="flex gap-2">
                  <Button type="button" size="lg" variant="secondary" onClick={() => setStep('conta')}>
                    <ArrowLeft /> {t('Voltar')}
                  </Button>
                  <Button type="submit" size="lg" className="flex-1" disabled={!nameOk || busy}>
                    {busy && <Loader2 className="animate-spin" />} {t('Entrar')}
                  </Button>
                </div>
              </form>
            )}
            {step === 'servidor' && (
              <>
                <h1 className="text-lg font-semibold">{t('Onde você quer jogar?')}</h1>
                <p className="text-sm text-muted-foreground">
                  {t('Os Vulkan costumam dar mais FPS em placas de vídeo atuais; os OpenGL rodam em qualquer placa.')} {t('Dá para trocar a qualquer momento no Início.')}
                </p>
                {lowRam && (
                  <p className="text-sm text-warning-fg">
                    {t('Seu PC tem {pc} GB de memória, abaixo dos {rec} GB recomendados. Feche programas pesados antes de jogar.', { pc: ram.systemRamGB, rec: ram.ramRecommendedGB })}
                  </p>
                )}
                <div role="radiogroup" aria-label={t('Servidor')} className="flex flex-col gap-2">
                  {servers.map((sv) => (
                    <button
                      key={sv.id}
                      type="button"
                      role="radio"
                      aria-checked={sv.id === serverId}
                      onClick={() => selectServer(sv.id)}
                      className={cn(
                        'flex cursor-pointer items-center gap-3 rounded-md border p-3 text-left transition-colors',
                        sv.id === serverId ? 'border-primary bg-primary-soft' : 'border-border bg-surface-2 hover:bg-accent',
                      )}
                    >
                      <ServerIcon server={sv} className="size-9" />
                      <span className="flex min-w-0 flex-col">
                        <span className="flex items-center gap-2 text-sm font-semibold">
                          {sv.name}
                          {sv.id === light?.id && <span className="rounded-sm bg-success-soft px-1.5 py-0.5 text-2xs font-medium text-success-fg">{t('Recomendado para o seu PC')}</span>}
                        </span>
                        <span className={cn('truncate text-xs', noVulkan && sv.group === 'Vulkan' ? 'text-warning-fg' : 'text-muted-foreground')}>
                          {noVulkan && sv.group === 'Vulkan' ? t('Sua placa de vídeo não roda Vulkan') : `${sv.main ? `${t('Servidor principal')} · ` : ''}Minecraft ${sv.mcVersion} · ${sv.group}`}
                        </span>
                      </span>
                    </button>
                  ))}
                </div>
                <Button
                  size="lg"
                  onClick={() => {
                    void prefetchServer()
                    navigate('/', { replace: true })
                  }}
                >
                  {t('Começar')}
                </Button>
              </>
            )}
          </motion.div>
        </AnimatePresence>
      </motion.section>
      <span className="absolute bottom-3 text-2xs text-muted-foreground">{artNotice()}</span>

    </div>
  )
}
