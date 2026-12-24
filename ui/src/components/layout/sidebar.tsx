import { ArrowUp, Download, Loader2, PanelLeftClose, PanelLeftOpen, Play, Plus, Search } from 'lucide-react'
import { AnimatePresence, motion } from 'motion/react'
import { useEffect, useState } from 'react'
import { Link, useLocation, useNavigate } from 'react-router'
import { useShallow } from 'zustand/react/shallow'
import { backend } from '@/backend'
import { CreateInstanceDialog } from '@/components/shared/create-instance-dialog'
import { ProfileIcon, profileLabel } from '@/components/shared/profile-icon'
import { ServerIcon } from '@/components/shared/server-art'
import { OblyviumMark } from '@/components/shared/oblyvium-mark'
import { Input } from '@/components/ui/input'
import { Kbd } from '@/components/ui/kbd'
import { Tooltip } from '@/components/ui/tooltip'
import { footerNav, isActive, mainNav, type NavItem } from '@/config/navigation'
import { t } from '@/i18n'
import { cn } from '@/lib/utils'
import { canSwitch, runOf, useLauncher, useServer } from '@/store/launcher'
import { AccountSwitcher } from './account-switcher'
import { SidebarItemMenu } from './sidebar-item-menu'

/** A busca da biblioteca: sem acento e sem maiúsculas. */
const fold = (v: string) => v.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase()
const matches = (name: string, query: string) => fold(name).includes(fold(query.trim()))

const fade = { initial: { opacity: 0, x: -4 }, animate: { opacity: 1, x: 0 }, exit: { opacity: 0, x: -4 }, transition: { duration: 0.12 } }

function NavLinkItem({ item, collapsed, badge }: { item: NavItem; collapsed: boolean; badge?: number }) {
  const { pathname } = useLocation()
  const active = isActive(item, pathname)
  const Icon = item.icon
  const link = (
    <Link
      to={item.to}
      aria-current={active ? 'page' : undefined}
      aria-label={collapsed ? t(item.label) : undefined}
      className={cn(
        'relative flex h-9 items-center gap-3 rounded-sm text-sm font-medium outline-none transition-colors duration-(--dur-fast) [@media(pointer:coarse)]:min-h-11',
        collapsed ? 'justify-center' : 'px-2.5',
        active ? 'text-foreground' : 'text-muted-foreground hover:bg-accent hover:text-foreground',
      )}
    >
      {active && (
        // Item ativo: fundo suave e um filete violeta encostado na borda do menu, que desliza entre os itens.
        <>
          <motion.span layoutId="nav-active-bg" className="absolute inset-0 rounded-sm bg-primary-soft/60" transition={{ type: 'spring', stiffness: 520, damping: 40 }} />
          <motion.span layoutId="nav-active-bar" className="absolute -left-2 inset-y-1.5 w-[3px] rounded-r-sm bg-primary" transition={{ type: 'spring', stiffness: 520, damping: 40 }} />
        </>
      )}
      <span className="relative">
        <Icon className={cn('size-[18px]', active && 'text-primary-light')} />
        {collapsed && !!badge && (
          <span className="absolute -right-2 -top-1.5 grid size-4 place-items-center rounded-full bg-primary-fill font-mono text-[10px] text-white">{badge}</span>
        )}
      </span>
      <AnimatePresence initial={false}>
        {!collapsed && (
          <motion.span {...fade} className="relative flex flex-1 items-center justify-between">
            {t(item.label)}
            {!!badge && <span className="rounded-full bg-primary-fill px-1.5 font-mono text-2xs text-white">{badge}</span>}
          </motion.span>
        )}
      </AnimatePresence>
    </Link>
  )
  return collapsed ? <Tooltip content={badge ? t('{label} · {n} ativos', { label: t(item.label), n: badge }) : t(item.label)}>{link}</Tooltip> : link
}

/** Os servidores oficiais, fixos no topo: clique abre o perfil, ▶ já joga. Sem criar, remover nem reordenar. */
function OfficialNav({ collapsed, query = '' }: { collapsed: boolean; query?: string }) {
  const officials = useLauncher(useShallow((s) => s.servers.filter((x) => x.kind === 'official' && matches(x.name, query))))
  const serverId = useLauncher((s) => s.serverId)
  const selectServer = useLauncher((s) => s.selectServer)
  const launchGame = useLauncher((s) => s.launchGame)
  const games = useLauncher((s) => s.games)
  const locked = useLauncher((s) => !canSwitch(s))
  const navigate = useNavigate()
  if (officials.length === 0) return null

  return (
    <div className="flex shrink-0 flex-col gap-0.5">
      {collapsed ? (
        <span className="mx-2 mb-1 h-px bg-border" />
      ) : (
        <span className="whitespace-nowrap pb-1 pl-2.5 font-mono text-2xs uppercase tracking-wider text-muted-2">{t('Servidores oficiais')}</span>
      )}
      {officials.map((s) => {
        const on = s.id === serverId
        const playing = s.id in games
        const btn = (
          <button
            type="button"
            disabled={locked && !on}
            aria-current={on ? 'true' : undefined}
            aria-label={collapsed ? s.name : undefined}
            onClick={() => {
              selectServer(s.id)
              navigate('/')
            }}
            className={cn(
              'flex h-12 shrink-0 cursor-pointer items-center gap-3 rounded-md text-sm transition-colors disabled:cursor-not-allowed disabled:opacity-50',
              collapsed ? 'w-full justify-center' : 'w-full pl-2 pr-14',
              on ? 'bg-accent text-foreground' : 'text-muted-foreground hover:bg-accent hover:text-foreground',
            )}
          >
            <span className="relative">
              <ServerIcon server={s} className="size-8" />
              {playing && <span className="absolute -bottom-1 -right-1 size-2.5 rounded-full border-2 border-sidebar bg-success-fg" aria-hidden />}
            </span>
            {!collapsed && (
              <span className="flex min-w-0 flex-1 flex-col text-left leading-tight">
                <span className="truncate">{s.name}</span>
                <span className="truncate font-mono text-2xs text-muted-2">{s.mcVersion}</span>
              </span>
            )}
          </button>
        )
        return (
          <SidebarItemMenu key={s.id} server={s} collapsed={collapsed}>
            {collapsed ? <Tooltip content={s.name}>{btn}</Tooltip> : btn}
            {!collapsed && (
              <Tooltip content={t('Jogar {name}', { name: s.name })}>
                <button
                  type="button"
                  disabled={locked || playing}
                  aria-label={t('Jogar {name}', { name: s.name })}
                  onClick={() => {
                    selectServer(s.id)
                    void launchGame()
                  }}
                  className="absolute right-8 top-1/2 grid size-6 -translate-y-1/2 cursor-pointer place-items-center rounded-sm text-primary-light opacity-0 transition-opacity hover:bg-border-2 focus-visible:opacity-100 disabled:hidden group-focus-within:opacity-100 group-hover:opacity-100"
                >
                  <Play className="size-3.5 fill-current" />
                </button>
              </Tooltip>
            )}
          </SidebarItemMenu>
        )
      })}
    </div>
  )
}

function InstancesNav({ collapsed, query = '' }: { collapsed: boolean; query?: string }) {
  const instances = useLauncher(useShallow((s) => s.servers.filter((x) => x.kind === 'instance' && matches(x.name, query))))
  const serverId = useLauncher((s) => s.serverId)
  const selectServer = useLauncher((s) => s.selectServer)
  const games = useLauncher((s) => s.games)
  const updates = useLauncher((s) => s.packUpdates)
  const switching = useLauncher((s) => s.packSwitch?.id)
  const locked = useLauncher((s) => !canSwitch(s))
  const navigate = useNavigate()
  const [creating, setCreating] = useState(false)
  // Modpacks do CurseForge esperando arquivos baixados à mão: ficam fora da lista até terminar, mas aparecem aqui
  // para reabrir a tela "Faltam N arquivos". Relê sempre que essa tela abre ou fecha.
  const missing = useLauncher((s) => s.missing)
  const openMissing = useLauncher((s) => s.openMissing)
  const [pending, setPending] = useState<{ id: string; title: string }[]>([])
  useEffect(() => {
    void backend().pendingModpacks().then(setPending, () => setPending([]))
  }, [missing])
  const reopen = async (p: { id: string; title: string }) => {
    const files = await backend().modpackMissing(p.id)
    if (files.length > 0) openMissing({ ...p, files })
  }

  const add = (
    <button
      type="button"
      onClick={() => setCreating(true)}
      aria-label={t('Criar modpack')}
      className={cn('grid shrink-0 cursor-pointer place-items-center rounded-sm text-muted-foreground transition-colors hover:bg-accent hover:text-foreground', collapsed ? 'size-9 self-center' : 'size-6')}
    >
      <Plus className="size-4" />
    </button>
  )

  return (
    <div className="flex min-h-0 flex-col gap-0.5">
      {collapsed ? (
        <span className="mx-2 mb-1 h-px bg-border" />
      ) : (
        <span className="flex items-center justify-between gap-2 whitespace-nowrap pb-1 pl-2.5 pr-1 font-mono text-2xs uppercase tracking-wider text-muted-2">
          {t('Seus modpacks')}
          <Tooltip content={t('Criar modpack')}>{add}</Tooltip>
        </span>
      )}
      <div className={cn('flex flex-col gap-0.5 overflow-y-auto', collapsed && '[scrollbar-width:none]')}>
        {instances.map((s) => {
          const on = s.id === serverId
          const playing = s.id in games
          const note = switching === s.id ? t('Atualizando…') : updates[s.id] ? t('Atualização disponível') : null
          const btn = (
            <button
              key={s.id}
              type="button"
              disabled={locked && !on}
              aria-current={on ? 'true' : undefined}
              aria-label={collapsed ? s.name : undefined}
              onClick={() => {
                selectServer(s.id)
                navigate('/')
              }}
              className={cn(
                'flex h-12 shrink-0 cursor-pointer items-center gap-3 rounded-md text-sm transition-colors disabled:cursor-not-allowed disabled:opacity-50',
                collapsed ? 'w-full justify-center' : 'w-full pl-2 pr-8',
                on ? 'bg-accent text-foreground' : 'text-muted-foreground hover:bg-accent hover:text-foreground',
              )}
            >
              <span className="relative">
                <ServerIcon server={s} className="size-8" />
                {playing && <span className="absolute -bottom-1 -right-1 size-2.5 rounded-full border-2 border-sidebar bg-success-fg" aria-hidden />}
                {note && (
                  <span className="absolute -right-1 -top-1 grid size-3.5 place-items-center rounded-full border-2 border-sidebar bg-primary text-white" aria-hidden>
                    {switching === s.id ? <Loader2 className="size-2 animate-spin" /> : <ArrowUp className="size-2" />}
                  </span>
                )}
              </span>
              {!collapsed && (
                <span className="flex min-w-0 flex-1 flex-col text-left leading-tight">
                  <span className="truncate">{s.name}</span>
                  {note ? (
                    <span className="truncate text-2xs font-medium text-primary">{note}</span>
                  ) : (
                    <span className="truncate font-mono text-2xs text-muted-2">
                      {s.loader} {s.mcVersion}
                    </span>
                  )}
                </span>
              )}
            </button>
          )
          return (
            <SidebarItemMenu key={s.id} server={s} collapsed={collapsed}>
              {collapsed ? <Tooltip content={`${s.name} · ${note ?? `${s.loader} ${s.mcVersion}`}`}>{btn}</Tooltip> : btn}
            </SidebarItemMenu>
          )
        })}
        {pending
          .filter((p) => matches(p.title, query))
          .map((p) => {
            const btn = (
              <button
                key={p.id}
                type="button"
                onClick={() => void reopen(p)}
                aria-label={collapsed ? p.title : undefined}
                className={cn(
                  'flex h-12 shrink-0 cursor-pointer items-center gap-3 rounded-md text-sm text-muted-foreground transition-colors hover:bg-accent hover:text-foreground',
                  collapsed ? 'w-full justify-center' : 'w-full pl-2 pr-2',
                )}
              >
                <span className="grid size-8 shrink-0 place-items-center rounded-md border border-dashed border-warning-fg/60 text-warning-fg">
                  <Download className="size-4" />
                </span>
                {!collapsed && (
                  <span className="flex min-w-0 flex-1 flex-col text-left leading-tight">
                    <span className="truncate">{p.title}</span>
                    <span className="truncate font-mono text-2xs text-warning-fg">{t('Faltam arquivos')}</span>
                  </span>
                )}
              </button>
            )
            return collapsed ? <Tooltip key={p.id} content={`${p.title} · ${t('Faltam arquivos')}`}>{btn}</Tooltip> : btn
          })}
        {collapsed ? (
          <Tooltip content={t('Criar modpack')}>{add}</Tooltip>
        ) : (
          instances.length === 0 && pending.length === 0 && (
            <button
              type="button"
              onClick={() => setCreating(true)}
              className="flex h-9 shrink-0 cursor-pointer items-center gap-2.5 rounded-sm px-2 font-sans text-sm text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
            >
              <span className="grid size-6 place-items-center rounded-md border border-dashed border-border-2">
                <Plus className="size-3.5" />
              </span>
              {t('Criar modpack')}
            </button>
          )
        )}
      </div>
      <CreateInstanceDialog open={creating} onOpenChange={setCreating} />
    </div>
  )
}

/**
 * Duas colunas: o trilho de ícones (páginas, console, configurações e conta), sempre visível, e a biblioteca
 * (busca, servidores oficiais, seus modpacks e perfis), que o botão do trilho ou a tecla [ escondem.
 */
export function Sidebar() {
  const collapsed = useLauncher((s) => s.sidebarCollapsed)
  const toggle = useLauncher((s) => s.toggleSidebar)
  const server = useServer()
  const profiles = useLauncher((s) => s.profiles)
  const profileId = useLauncher((s) => s.profileId)
  const selectProfile = useLauncher((s) => s.selectProfile)
  const activeTasks = useLauncher((s) => s.tasks.filter((x) => x.status === 'active').length)
  const run = useLauncher((s) => runOf(s, s.serverId))
  // Perfil do servidor com jogo aberto não troca; com outro jogo aberto, este servidor está livre.
  const locked = useLauncher((s) => s.launch.state === 'preparing') || run === 'running'
  const [query, setQuery] = useState('')

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const el = e.target as HTMLElement
      if (e.key === '[' && !e.ctrlKey && !e.metaKey && !['INPUT', 'TEXTAREA'].includes(el.tagName) && !el.isContentEditable) toggle()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [toggle])

  return (
    <>
      <nav aria-label={t('Navegação principal')} className="flex h-full w-16 shrink-0 flex-col items-center gap-1.5 border-r border-border bg-sidebar py-3">
        <Link to="/" className="mb-3 grid size-10 place-items-center rounded-md" aria-label={t('Oblyvium Launcher, início')}>
          <OblyviumMark className="size-7 text-primary-light" />
        </Link>
        <div className="flex w-full flex-col gap-1 px-2.5">
          {mainNav.map((item) => (
            <NavLinkItem key={item.to} item={item} collapsed badge={item.to === '/downloads' ? activeTasks : undefined} />
          ))}
        </div>
        <Tooltip content={<span className="flex items-center gap-2">{collapsed ? t('Mostrar biblioteca') : t('Esconder biblioteca')} <Kbd className="border-background/30 bg-transparent text-background">[</Kbd></span>}>
          <button
            type="button"
            onClick={toggle}
            aria-label={collapsed ? t('Mostrar biblioteca') : t('Esconder biblioteca')}
            aria-expanded={!collapsed}
            className="mt-1 grid size-11 cursor-pointer place-items-center rounded-md text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
          >
            {collapsed ? <PanelLeftOpen className="size-[18px]" /> : <PanelLeftClose className="size-[18px]" />}
          </button>
        </Tooltip>
        {/* Biblioteca escondida: os servidores e modpacks continuam no trilho, só com o ícone. */}
        {collapsed ? (
          <div className="flex min-h-0 w-full flex-1 flex-col gap-2 overflow-y-auto px-2.5 pt-2 [scrollbar-width:none]">
            <OfficialNav collapsed />
            <InstancesNav collapsed />
          </div>
        ) : (
          <div className="flex-1" />
        )}
        <div className="flex w-full flex-col gap-1 px-2.5">
          {footerNav.map((item) => (
            <NavLinkItem key={item.to} item={item} collapsed />
          ))}
        </div>
        <AccountSwitcher collapsed />
      </nav>

      <motion.aside
        aria-label={t('Biblioteca')}
        initial={false}
        animate={{ width: collapsed ? 0 : 264 }}
        transition={{ type: 'spring', stiffness: 380, damping: 38 }}
        className="h-full shrink-0 overflow-hidden border-r border-border bg-sidebar"
        inert={collapsed || undefined}
      >
        <div className="flex h-full w-[264px] flex-col gap-5 px-3 py-4">
          <label className="relative flex shrink-0 items-center">
            <span className="sr-only">{t('Buscar na biblioteca')}</span>
            <Search className="pointer-events-none absolute left-3 size-4 text-muted-2" aria-hidden />
            <Input value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t('Buscar')} className="h-10 rounded-md pl-9" />
          </label>

          <OfficialNav collapsed={false} query={query} />

          <InstancesNav collapsed={false} query={query} />

          {server && server.kind === 'official' && profiles.length > 1 && (
            <div className="flex min-h-0 flex-col gap-0.5">
              <span className="flex items-center gap-2 whitespace-nowrap px-2.5 pb-1 font-mono text-2xs uppercase tracking-wider text-muted-2">
                <ServerIcon server={server} className="size-4" />
                <span className="truncate">{t('Perfis · {name}', { name: server.name })}</span>
              </span>
              <div className="flex flex-col gap-0.5 overflow-y-auto">
                {profiles.map((p) => {
                  const on = p.id === profileId
                  const playing = on && run === 'running'
                  return (
                    <button
                      key={p.id}
                      type="button"
                      onClick={() => selectProfile(p.id)}
                      disabled={locked && !on}
                      aria-pressed={on}
                      className={cn(
                        'flex h-9 shrink-0 cursor-pointer items-center gap-2.5 rounded-md px-2.5 text-sm transition-colors disabled:cursor-not-allowed disabled:opacity-50',
                        on ? 'bg-accent text-foreground' : 'text-muted-foreground hover:bg-accent hover:text-foreground',
                      )}
                    >
                      <ProfileIcon name={p.icon} className={cn('size-[18px]', on && 'text-primary-light')} />
                      <span className="truncate">{profileLabel(p)}</span>
                      {playing && <span className="ml-auto font-mono text-2xs text-success-fg">{t('jogando')}</span>}
                    </button>
                  )
                })}
              </div>
            </div>
          )}
        </div>
      </motion.aside>
    </>
  )
}
