import { ArrowUp, Clock, Download, ExternalLink, Loader2, Newspaper, Plus, Settings2 } from 'lucide-react'
import { AnimatePresence, motion, type Variants } from 'motion/react'
import { useEffect, useState } from 'react'
import { Link } from 'react-router'
import { useShallow } from 'zustand/react/shallow'
import { backend, type ServerInfo } from '@/backend'
import { PlayButton } from '@/components/shared/play-button'
import { ProfileIcon, profileLabel } from '@/components/shared/profile-icon'
import { hasRealArt, ServerArt, ServerIcon } from '@/components/shared/server-art'
import jormungandr from '@/assets/scene/jormungandr.webp'
import { Button } from '@/components/ui/button'
import { Progress } from '@/components/ui/progress'
import { Select } from '@/components/ui/select'
import { Tooltip } from '@/components/ui/tooltip'
import { locale, t } from '@/i18n'
import { useAsync } from '@/lib/use-async'
import { playTimeLabel } from '@/lib/play-time'
import { activeVariant, groupName, groupOf, liveState, serverGroups, variantName, type LiveState } from '@/lib/server-groups'
import { cn, formatDate } from '@/lib/utils'
import { canSwitch, runOf, useLauncher, useProfile, useServer, type Task } from '@/store/launcher'

// Início: a arte do servidor (sem ela, o cenário em camadas do site, com parallax)
// ocupa a área de conteúdo e se desfaz em desfoque no fundo. O texto e o Jogar ficam embaixo à esquerda e os cartões por
// último. Os dados técnicos do servidor ficam em Gerenciar → Configurações.

const stagger: Variants = { show: { transition: { staggerChildren: 0.06 } } }
const rise: Variants = { hidden: { opacity: 0, y: 12 }, show: { opacity: 1, y: 0, transition: { type: 'spring', stiffness: 260, damping: 26 } } }

function Art({ server }: { server: ServerInfo }) {
  return (
    <AnimatePresence initial={false}>
      <motion.div
        key={server.id}
        aria-hidden
        className="absolute inset-0 -z-10 overflow-hidden"
        initial={{ opacity: 0 }}
        animate={{ opacity: 1 }}
        exit={{ opacity: 0 }}
        transition={{ duration: 0.5 }}
      >
        {hasRealArt(server) ? <ServerArt server={server} className="absolute inset-0 size-full" /> : <img src={jormungandr} alt="" className="absolute inset-0 size-full object-cover" />}
        {/* Desfoque do site (o vidro do cabeçalho do oblyvium.com.br), entrando aos poucos no pé da arte. */}
        <div className="absolute inset-0 bg-background/85 backdrop-blur-md [mask-image:linear-gradient(to_top,#000_30%,transparent_70%)] supports-[not(backdrop-filter:blur(0))]:bg-background" />
        <div className="absolute inset-0 bg-[linear-gradient(to_top,var(--background)_26%,transparent_44%)]" />
        <div className="absolute inset-0 bg-[radial-gradient(110%_80%_at_0%_100%,color-mix(in_srgb,var(--background)_85%,transparent)_0%,transparent_65%)]" />
      </motion.div>
    </AnimatePresence>
  )
}

/** Linha da ficha do servidor: rótulo à esquerda, valor à direita. */
function Fact({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="flex items-baseline justify-between gap-3 border-t border-border py-2 text-xs first:border-t-0">
      <dt className="text-muted-foreground">{label}</dt>
      <dd className="min-w-0 truncate text-right font-mono text-foreground">{children}</dd>
    </div>
  )
}

function formatPlayTime(ms: number) {
  const h = Math.floor(ms / 3_600_000)
  const m = Math.floor((ms % 3_600_000) / 60_000)
  return h > 0 ? `${h} h ${m} min` : `${m} min`
}

function InstanceSheet({ server }: { server: ServerInfo }) {
  const s = backend().instanceSettings(server.id)
  return (
    <motion.aside variants={rise} aria-label={t('Seu modpack')} className="min-w-0 rounded-lg border border-border bg-card p-4">
      <div className="flex items-center gap-2.5 pb-2">
        <ServerIcon server={server} className="size-8" />
        <span className="min-w-0 flex-1 truncate text-sm font-semibold">{server.name}</span>
      </div>
      <dl>
        <Fact label={t('Versão')}>
          {server.mcVersion} · {server.loader}
        </Fact>
        {s.loaderVersion && <Fact label={t('Loader')}>{s.loaderVersion}</Fact>}
        <Fact label={t('Tempo jogado')}>{formatPlayTime(s.playTimeMs)}</Fact>
        <Fact label={t('Última vez')}>{s.lastPlayed ? formatDate(s.lastPlayed) : t('nunca')}</Fact>
        {s.source?.name && <Fact label={t('Origem')}>{s.source.name}</Fact>}
      </dl>
    </motion.aside>
  )
}

const toneChip = { success: 'border-success-line text-success-fg', warning: 'border-warning-line text-warning-fg', danger: 'border-danger-line text-danger-fg' }

/** Etiquetas sobre o nome: o estado do servidor oficial (ou a versão do modpack) e o tempo de jogo. */
function HeroChips({ server, state, playTimeMs }: { server: ServerInfo; state: LiveState | null; playTimeMs: number }) {
  const chip = 'rounded-full border border-border-2 bg-background/80 px-2.5 py-1 font-mono text-xs text-muted-foreground backdrop-blur-sm'
  return (
    <div className="flex flex-wrap gap-2">
      {server.kind === 'instance' ? (
        <span className={chip}>
          Minecraft {server.mcVersion} · {server.loader}
        </span>
      ) : (
        <span role="status" className={cn(chip, state && toneChip[state.tone])}>
          ● {state?.text ?? t('Consultando o servidor…')}
        </span>
      )}
      <span className={chip}>{playTimeLabel(playTimeMs)}</span>
    </div>
  )
}

/** Uma linha abaixo do Jogar: o que está baixando ou o que falta baixar. Sem nada pendente, não aparece. */
function DownloadLine({ missing, tasks }: { missing: number; tasks: Task[] }) {
  const [task] = tasks
  if (task)
    return (
      <Link to="/downloads" className="flex max-w-[420px] flex-col gap-1.5 text-xs hover:underline">
        <span className="flex justify-between gap-3">
          <span className="truncate">{tasks.length > 1 ? t('{title} e mais {n}', { title: task.title, n: tasks.length - 1 }) : task.title}</span>
          <span className="font-mono text-muted-foreground">{task.progress != null ? `${Math.round(task.progress)}%` : '…'}</span>
        </span>
        <Progress value={task.progress ?? 0} label={task.title} />
      </Link>
    )
  if (!missing) return null
  return (
    <p className="flex items-center gap-2 text-xs text-muted-foreground">
      <Download className="size-3.5" aria-hidden /> {t('Baixa cerca de {n} MB antes de abrir', { n: Math.ceil(missing / 1024 / 1024).toLocaleString(locale()) })}
    </p>
  )
}

function Panel({ title, icon, action, children, className }: { title: string; icon: React.ReactNode; action?: React.ReactNode; children: React.ReactNode; className?: string }) {
  return (
    <motion.section variants={rise} aria-label={title} className={cn('flex min-w-0 flex-col gap-3 rounded-lg border border-border bg-card p-4', className)}>
      <div className="flex items-center gap-2">
        <span className="text-muted-foreground [&_svg]:size-4">{icon}</span>
        <h2 className="flex-1 text-sm font-semibold">{title}</h2>
        {action}
      </div>
      {children}
    </motion.section>
  )
}

function NewsLink({ link, children, className }: { link: string | null; children: React.ReactNode; className?: string }) {
  if (!link) return <span className={className}>{children}</span>
  return (
    <button type="button" onClick={() => backend().openExternal(link)} className={cn('cursor-pointer text-left hover:underline', className)}>
      {children}
    </button>
  )
}

/** Notícias em destaque: a mais recente grande, as seguintes em lista ao lado. */
function NewsPanel({ className }: { className?: string }) {
  const { data, loading } = useAsync(() => backend().news(), [])
  const items = data ?? []
  const [first, ...rest] = items
  return (
    <Panel title={t('Notícias')} icon={<Newspaper />} className={cn('@container', className)}>
      {loading ? (
        <div className="grid flex-1 gap-4 @lg:grid-cols-[1.5fr_1fr]">
          <div className="h-28 animate-pulse rounded-md bg-surface-2" />
          <div className="h-28 animate-pulse rounded-md bg-surface-2" />
        </div>
      ) : !first ? (
        <p className="flex flex-1 items-center text-sm text-muted-foreground">{data == null ? t('Não foi possível carregar as notícias agora.') : t('Nenhuma notícia publicada.')}</p>
      ) : (
        <div className="grid flex-1 gap-4 @lg:grid-cols-[1.5fr_1fr]">
          <article className="flex min-w-0 flex-col gap-2">
            <span className="font-mono text-2xs uppercase tracking-wider text-primary-light">
              {formatDate(first.date)}
              {first.author ? ` · ${first.author}` : ''}
            </span>
            <NewsLink link={first.link} className="text-lg font-semibold leading-snug">
              {first.title}
            </NewsLink>
            {first.summary && <p className="line-clamp-3 text-sm leading-relaxed text-muted-foreground">{first.summary}</p>}
            {first.link && (
              <button type="button" onClick={() => backend().openExternal(first.link!)} className="mt-auto flex w-fit cursor-pointer items-center gap-1.5 pt-1 text-xs font-medium text-primary-light hover:underline">
                {t('Ler notícia')} <ExternalLink className="size-3" />
              </button>
            )}
          </article>
          {rest.length > 0 && (
            <ul className="flex min-w-0 flex-col divide-y divide-border border-border @lg:border-l @lg:pl-4">
              {rest.slice(0, 3).map((n, i) => (
                <li key={i} className="flex flex-col gap-0.5 py-2 first:pt-0 last:pb-0">
                  <span className="font-mono text-2xs text-muted-2">{formatDate(n.date)}</span>
                  <NewsLink link={n.link} className="line-clamp-2 text-sm font-medium">
                    {n.title}
                  </NewsLink>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </Panel>
  )
}

/** Tempo jogado: o servidor ou modpack selecionado em destaque e os outros embaixo, do mais jogado ao menos. Clicar seleciona. */
function PlayTimePanel({ className }: { className?: string }) {
  const servers = useLauncher((s) => s.servers)
  const serverId = useLauncher((s) => s.serverId)
  const variants = useLauncher((s) => s.variants)
  const selectServer = useLauncher((s) => s.selectServer)
  const locked = useLauncher((s) => !canSwitch(s))
  const rows = [...serverGroups(servers), ...servers.filter((s) => s.kind === 'instance').map((s) => [s])]
    .map((group) => ({ server: activeVariant(group, serverId, variants), name: groupName(group), ms: groupPlayTime(group) }))
    .sort((a, b) => Number(b.server.id === serverId) - Number(a.server.id === serverId) || b.ms - a.ms)
    .slice(0, 5)

  return (
    <Panel title={t('Tempo jogado')} icon={<Clock />} className={className}>
      <ul className="flex flex-col gap-0.5">
        {rows.map(({ server, name, ms }) => {
          const on = server.id === serverId
          return (
            <li key={server.id}>
              <button
                type="button"
                disabled={locked && !on}
                aria-current={on ? 'true' : undefined}
                onClick={() => selectServer(server.id)}
                className={cn(
                  'flex w-full cursor-pointer items-center gap-2.5 rounded-sm px-1.5 py-1 text-left text-sm transition-colors disabled:cursor-not-allowed disabled:opacity-50',
                  on ? 'bg-primary-soft/60 text-foreground' : 'text-muted-foreground hover:bg-accent hover:text-foreground',
                )}
              >
                <ServerIcon server={server} className="size-6" />
                <span className="min-w-0 flex-1 truncate">{name}</span>
                <span className="whitespace-nowrap font-mono text-xs">{ms > 0 ? formatPlayTime(ms) : '—'}</span>
              </button>
            </li>
          )
        })}
      </ul>
    </Panel>
  )
}

/** O tempo jogado somado das versões do servidor. */
const groupPlayTime = (group: ServerInfo[]) => group.reduce((ms, s) => ms + backend().playTimeMs(s.id), 0)

const STATUS_EVERY_MS = 30_000

/** O estado do servidor oficial selecionado, conferido de novo a cada 30 s com a janela à vista; `null` até a primeira resposta. */
function useLiveState(server: ServerInfo | null, name: string): LiveState | null {
  const id = server?.kind === 'official' && server.address ? server.id : null
  const [state, setState] = useState<{ id: string; value: LiveState } | null>(null)
  useEffect(() => {
    if (!id) return
    let live = true
    const read = async () => {
      if (document.hidden) return
      const [ping, site] = await Promise.all([backend().serverStatus(id).catch(() => null), backend().siteStatus().catch(() => [])])
      if (live) setState({ id, value: liveState(name, ping, site, new Date()) })
    }
    void read()
    const timer = window.setInterval(read, STATUS_EVERY_MS)
    document.addEventListener('visibilitychange', read)
    return () => {
      live = false
      window.clearInterval(timer)
      document.removeEventListener('visibilitychange', read)
    }
  }, [id, name])
  return state && state.id === id ? state.value : null
}

export function HomePage() {
  const server = useServer()
  const profile = useProfile()
  const profiles = useLauncher((s) => s.profiles)
  const selectProfile = useLauncher((s) => s.selectProfile)
  const locked = useLauncher((s) => s.launch.state === 'preparing' || runOf(s, s.serverId) === 'running')
  const tasks = useLauncher(useShallow((s) => s.tasks.filter((x) => x.status === 'active')))
  const servers = useLauncher((s) => s.servers)
  const selectServer = useLauncher((s) => s.selectServer)
  const group = server ? groupOf(server, servers) : []
  const name = group.length ? groupName(group) : ''
  const state = useLiveState(server, name)
  // Só com nada baixando: durante o download o painel já mostra o andamento.
  const missing = useAsync(
    () => (server?.kind === 'official' && tasks.length === 0 ? backend().missingDownload(server.id).catch(() => 0) : Promise.resolve(0)),
    [server?.id, tasks.length],
  ).data
  const packUpdate = useLauncher((s) => (s.serverId ? s.packUpdates[s.serverId] : undefined))
  const packSwitching = useLauncher((s) => s.packSwitch != null && s.packSwitch.id === s.serverId)

  if (!server || !profile) {
    return <p className="p-6 text-sm text-muted-foreground">{t('Nenhum servidor disponível na distribuição.')}</p>
  }
  return (
    <motion.div variants={stagger} initial="hidden" animate="show" className="flex min-h-[calc(100vh-2.5rem)] flex-col">
      <div className="mx-auto flex w-full max-w-[1400px] flex-1 flex-col gap-4 p-4">
        {/* Destaque: a arte num quadro, com o nome, as etiquetas e o Jogar embaixo à esquerda. */}
        <div className="relative isolate flex min-h-[380px] flex-1 items-end overflow-hidden rounded-xl border border-border p-7">
          <Art server={server} />
          {/* Destaque: nome do servidor sobre a arte, embaixo à esquerda. */}
          <AnimatePresence mode="wait" initial={false}>
            <motion.section
              key={server.id}
              aria-label={t('Servidor selecionado')}
              initial={{ opacity: 0, y: 14 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -8 }}
              transition={{ duration: 0.3, ease: [0.2, 0.8, 0.2, 1] }}
              className="flex min-w-0 max-w-[760px] flex-1 flex-col gap-3"
            >
              <HeroChips server={server} state={server.address ? state : null} playTimeMs={groupPlayTime(group)} />
              <h1 className="font-display text-5xl font-bold leading-[1.05] text-foreground [text-shadow:0_2px_18px_var(--background)]">{name}</h1>
              {/* Ornamento da forja: filete com losango. */}
              <span className="flex items-center gap-2" aria-hidden>
                <span className="h-px w-12 bg-primary" />
                <span className="size-1.5 rotate-45 bg-primary" />
                <span className="h-px w-24 bg-[linear-gradient(90deg,var(--primary),transparent)]" />
              </span>
              {server.description && <p className="max-w-[500px] text-sm leading-relaxed text-muted-foreground">{server.description}</p>}

              <div className="flex flex-wrap items-center gap-2 pt-2">
                <PlayButton />
                {group.length > 1 && (
                  <Select
                    aria-label={t('Versão do jogo')}
                    value={server.id}
                    onValueChange={selectServer}
                    options={group.map((s) => ({ value: s.id, label: variantName(s, group), hint: s.group === 'Vulkan' ? t('mais FPS em placas atuais') : t('roda em qualquer placa') }))}
                    className="h-12 min-w-32 rounded-md px-4 font-medium"
                  />
                )}
                <Button variant="secondary" size="lg" asChild className="h-12 px-5">
                  <Link to="/perfil">{t('Gerenciar')}</Link>
                </Button>
                {(packSwitching || packUpdate) && (
                  <Button variant="secondary" size="lg" asChild className="h-12 border-primary/60 px-5 text-primary">
                    <Link to="/perfil">
                      {packSwitching ? <Loader2 className="animate-spin" /> : <ArrowUp />}
                      {packSwitching ? t('Atualizando…') : t('Atualizar para {version}', { version: packUpdate! })}
                    </Link>
                  </Button>
                )}
                {server.loader !== 'Vanilla' && (
                  <Button variant="secondary" size="lg" asChild className="h-12 px-5">
                    <Link to="/descobrir?tipo=mod">
                      <Plus /> {t('Adicionar mods')}
                    </Link>
                  </Button>
                )}
                <Tooltip content={t('Configurações do perfil')} side="top">
                  <Button variant="secondary" size="icon" className="size-12" asChild>
                    <Link to="/perfil?aba=config" aria-label={t('Configurações do perfil')}>
                      <Settings2 />
                    </Link>
                  </Button>
                </Tooltip>
              </div>

              <DownloadLine missing={missing ?? 0} tasks={tasks} />

              {/* Perfis antigos (criados em versões anteriores): trocar sem sair do Início. */}
              {server.kind === 'official' && profiles.length > 1 && (
                <div role="radiogroup" aria-label={t('Escolher perfil')} className="flex flex-wrap items-center gap-1.5">
                  {profiles.map((p) => {
                    const on = p.id === profile.id
                    return (
                      <button
                        key={p.id}
                        type="button"
                        role="radio"
                        aria-checked={on}
                        disabled={locked && !on}
                        onClick={() => selectProfile(p.id)}
                        className={cn(
                          'inline-flex h-7 cursor-pointer items-center gap-2 rounded-sm border px-2.5 text-xs transition-colors disabled:cursor-not-allowed disabled:opacity-50',
                          on ? 'border-primary-line bg-primary-soft text-foreground' : 'border-border bg-card text-muted-foreground hover:text-foreground',
                        )}
                      >
                        <ProfileIcon name={p.icon} className={cn('size-3.5', on && 'text-primary-light')} />
                        {profileLabel(p)}
                      </button>
                    )
                  })}
                </div>
              )}
            </motion.section>
          </AnimatePresence>
          {!hasRealArt(server) && <span className="absolute bottom-3 right-4 text-2xs text-muted-2">{t('Arte conceitual, não é uma captura do servidor')}</span>}
        </div>

        {/* Embaixo: a ficha do modpack, as notícias e o tempo jogado. */}
        <div className={cn('grid gap-4 md:grid-cols-2', server.kind === 'instance' ? 'xl:grid-cols-4' : 'xl:grid-cols-3')}>
          {server.kind === 'instance' && <InstanceSheet key={server.id} server={server} />}
          <NewsPanel className={cn('xl:col-span-2', server.kind === 'instance' && 'md:order-last xl:order-none md:col-span-2')} />
          <PlayTimePanel />
        </div>
      </div>
    </motion.div>
  )
}
