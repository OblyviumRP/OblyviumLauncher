import { Check, ChevronLeft, ChevronRight, Download, Loader2, Package, Search } from 'lucide-react'
import { AnimatePresence, motion } from 'motion/react'
import { useEffect, useState } from 'react'
import { Link, useNavigate, useSearchParams } from 'react-router'
import { backend, type ContentSource, type DiscoverType, type SearchHit } from '@/backend'
import { EmptyState, Page, PageHeader } from '@/components/shared/page'
import { ProfileIcon, profileLabel } from '@/components/shared/profile-icon'
import { ServerIcon } from '@/components/shared/server-art'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Select } from '@/components/ui/select'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { installProject, useInstallState } from '@/lib/install'
import { categoryLabel, locale, t, tn } from '@/i18n'
import { useAsync } from '@/lib/use-async'
import { cn, formatCount, formatDate } from '@/lib/utils'
import { useLauncher, useProfile, useServer } from '@/store/launcher'

const types: { id: DiscoverType; label: string }[] = [
  { id: 'mod', label: 'Mods' },
  { id: 'resourcepack', label: 'Resource packs' },
  { id: 'shader', label: 'Shaders' },
  { id: 'modpack', label: 'Modpacks' },
]

const sources: { id: ContentSource; label: string }[] = [
  { id: 'modrinth', label: 'Modrinth' },
  { id: 'curseforge', label: 'CurseForge' },
]

// Rótulos em português; traduzidos na hora de mostrar.
const sorts = [
  { value: 'relevance', label: 'Relevância' },
  { value: 'downloads', label: 'Downloads' },
  { value: 'updated', label: 'Atualizados' },
  { value: 'newest', label: 'Novos' },
]

export function ProjectIcon({ url, className }: { url: string | null; className?: string }) {
  const [failed, setFailed] = useState(false)
  if (url && !failed) return <img src={url} alt="" loading="lazy" onError={() => setFailed(true)} className={cn('shrink-0 rounded-md bg-surface-2 object-cover', className)} />
  return (
    <span className={cn('grid shrink-0 place-items-center rounded-md bg-surface-2 text-muted-2', className)} aria-hidden>
      <Package className="size-1/2" />
    </span>
  )
}

export function ModpackInstallButton({ id, title, installed, size, versionId }: { id: string; title: string; installed: boolean; size?: 'sm'; versionId?: string }) {
  const [busy, setBusy] = useState(false)
  const installModpack = useLauncher((s) => s.installModpack)
  const selectServer = useLauncher((s) => s.selectServer)
  const navigate = useNavigate()
  const run = async () => {
    setBusy(true)
    const newId = await installModpack(id, title, versionId)
    setBusy(false)
    if (newId) {
      selectServer(newId)
      navigate('/perfil')
    }
  }
  if (busy)
    return (
      <Button variant="soft" size={size} disabled>
        <Loader2 className="animate-spin" /> {t('Instalando')}
      </Button>
    )
  return (
    <Button size={size} variant={installed ? 'secondary' : 'default'} onClick={run}>
      <Download /> {installed ? t('Instalar de novo') : t('Criar modpack')}
    </Button>
  )
}

export function InstallButton({ id, title, installed, size }: { id: string; title: string; installed: boolean; size?: 'sm' }) {
  const state = useInstallState(id, installed)
  if (state === 'installed')
    return (
      <Button variant="secondary" size={size} asChild>
        <Link to="/perfil?aba=mods">
          <Check className="text-success-fg" /> {t('Instalado')}
        </Link>
      </Button>
    )
  if (state === 'installing')
    return (
      <Button variant="soft" size={size} disabled>
        <Loader2 className="animate-spin" /> {t('Instalando')}
      </Button>
    )
  return (
    <Button size={size} onClick={() => installProject(id, title)}>
      <Download /> {t('Instalar')}
    </Button>
  )
}

function useDebounced<T>(value: T, ms: number) {
  const [v, setV] = useState(value)
  useEffect(() => {
    const t = window.setTimeout(() => setV(value), ms)
    return () => window.clearTimeout(t)
  }, [value, ms])
  return v
}

export function DiscoverPage() {
  const server = useServer()
  const profile = useProfile()
  const rev = useLauncher((s) => s.contentRev)
  const servers = useLauncher((s) => s.servers)
  const profiles = useLauncher((s) => s.profiles)
  const selectServer = useLauncher((s) => s.selectServer)
  const [params, setParams] = useSearchParams()
  const type = ((params.get('tipo') as DiscoverType) || 'mod') as DiscoverType
  const modpacks = type === 'modpack'
  const source: ContentSource = params.get('fonte') === 'curseforge' ? 'curseforge' : 'modrinth'
  const sourceLabel = sources.find((s) => s.id === source)!.label
  const [q, setQ] = useState('')
  const [sort, setSort] = useState('relevance')
  const [cats, setCats] = useState<string[]>([])
  const [paging, setPaging] = useState({ key: '', offset: 0 })
  const query = useDebounced(q, 350)
  const loaderless = server?.loader === 'Vanilla'

  // Outro filtro volta à página 1 já neste render, sem um pedido com o deslocamento velho.
  const filterKey = [type, source, query, sort, cats.join(',')].join('|')
  const offset = paging.key === filterKey ? paging.offset : 0
  const setOffset = (f: (o: number) => number) => setPaging({ key: filterKey, offset: f(offset) })

  const categories = useAsync(() => backend().categories(type, source), [type, source])
  const results = useAsync(
    () => (type === 'mod' && loaderless && !modpacks ? Promise.resolve({ hits: [] as SearchHit[], total: 0, pageSize: 20 }) : backend().search({ query, type, source, categories: cats, sort, offset })),
    [type, source, query, sort, cats.join(','), offset, server?.id, profile?.id, rev],
  )
  const data = results.data
  const pages = data ? Math.ceil(data.total / data.pageSize) : 0
  const page = data ? Math.floor(offset / data.pageSize) + 1 : 1

  return (
    <Page>
      <PageHeader
        title={t('Descobrir')}
        description={
          modpacks
            ? t('Modpacks do {source}. Instalar cria um modpack seu, que entra em qualquer servidor, menos no Oblyvium.', { source: sourceLabel })
            : t('Mods, shaders e resource packs para os seus modpacks.')
        }
      />
      <div className="flex flex-wrap items-end gap-x-4 gap-y-3">
        {!modpacks && server && profile && (
          <div className="flex flex-col gap-1.5">
            <div className="flex items-center gap-3 rounded-lg border border-border bg-card py-2 pl-2.5 pr-2">
              <ServerIcon server={server} className="size-10" />
              <div className="flex min-w-0 flex-col">
                <span className="font-mono text-2xs uppercase tracking-wide text-muted-2">{t('Instalando em')}</span>
                <Select
                  aria-label={t('Instalando em')}
                  value={server.id}
                  onValueChange={selectServer}
                  className="h-7 min-w-56 border-transparent bg-transparent px-1 -ml-1 text-sm font-semibold text-foreground"
                  options={[...servers.filter((s) => s.kind === 'official'), ...servers.filter((s) => s.kind === 'instance')].map((s) => ({
                    value: s.id,
                    label: `${s.name} · ${s.loader === 'Vanilla' ? 'Vanilla' : s.loader} ${s.mcVersion}`,
                    group: s.kind === 'official' ? t('Oficiais') : t('Seus modpacks'),
                  }))}
                />
                {server.kind === 'official' && profiles.length > 1 && (
                  <span className="inline-flex items-center gap-1 text-xs text-muted-foreground">
                    <ProfileIcon name={profile.icon} className="size-3.5 text-primary-light" />
                    {profileLabel(profile)}
                  </span>
                )}
              </div>
            </div>
            <p className={cn('text-xs', type === 'mod' && loaderless ? 'text-warning-fg' : 'text-muted-2')}>
              {type === 'mod' && loaderless ? t('Este modpack não aceita mods. Troque o modpack acima.') : t('Só aparece o que roda nesse modpack.')}
            </p>
          </div>
        )}
        <div className="ml-auto flex flex-wrap items-center gap-2 self-start">
          <Tabs
            value={source}
            onValueChange={(v) => {
              setCats([])
              setParams({ tipo: type, fonte: v }, { replace: true })
            }}
            variant="pill"
          >
            <TabsList aria-label={t('Fonte')}>
              {sources.map((s) => (
                <TabsTrigger key={s.id} value={s.id}>
                  {s.label}
                </TabsTrigger>
              ))}
            </TabsList>
          </Tabs>
          <Tabs
            value={type}
            onValueChange={(v) => {
              setCats([])
              setParams({ tipo: v, fonte: source }, { replace: true })
            }}
            variant="pill"
          >
            <TabsList aria-label={t('Tipo de conteúdo')}>
              {types.map((ty) => (
                <TabsTrigger key={ty.id} value={ty.id}>
                  {t(ty.label)}
                </TabsTrigger>
              ))}
            </TabsList>
          </Tabs>
        </div>
      </div>
      <div className="flex flex-wrap gap-2">
        <label className="relative min-w-64 flex-1">
          <span className="sr-only">{t('Buscar')}</span>
          <Search className="pointer-events-none absolute left-3 top-1/2 size-4 -translate-y-1/2 text-muted-2" />
          <Input value={q} onChange={(e) => setQ(e.target.value)} placeholder={t('Buscar {what}…', { what: t(types.find((ty) => ty.id === type)!.label).toLowerCase() })} className="h-10 pl-9 text-base" />
        </label>
        <Select aria-label={t('Ordenar')} value={sort} onValueChange={setSort} className="h-10" options={sorts.map((o) => ({ value: o.value, label: t(o.label) }))} />
      </div>

      <div className="flex flex-col gap-4">
        <fieldset aria-label={t('Categorias')}>
            <div className="flex flex-wrap gap-2">
              {(categories.data ?? []).map((c) => {
                const on = cats.includes(c)
                return (
                  <button
                    key={c}
                    type="button"
                    aria-pressed={on}
                    onClick={() => setCats((s) => (on ? s.filter((x) => x !== c) : [...s, c]))}
                    className={cn(
                      'h-9 cursor-pointer rounded-full border px-3.5 text-sm transition-colors',
                      on ? 'border-primary-line bg-primary-soft text-foreground' : 'border-border-2 text-muted-foreground hover:text-foreground',
                    )}
                  >
                    {categoryLabel(c)}
                  </button>
                )
              })}
              {categories.loading && <span className="text-xs text-muted-2">{t('Carregando…')}</span>}
            </div>
        </fieldset>

        <div className="flex min-w-0 flex-col gap-3">
          <span className="text-xs text-muted-foreground" aria-live="polite">
            {results.loading ? t('Buscando…') : data ? tn(data.total, '{n} resultado', '{n} resultados') : ''}
          </span>
          {type === 'mod' && loaderless ? (
            <EmptyState icon={<Package />} title={server?.kind === 'instance' ? t('Modpack sem loader') : t('Servidor sem mods')}>
              {t('{name} roda Minecraft sem loader. Procure resource packs ou shaders.', { name: server?.name ?? '' })}
            </EmptyState>
          ) : results.error ? (
            <EmptyState icon={<Search />} title={t('Busca indisponível')} action={<Button variant="secondary" onClick={results.reload}>{t('Tentar de novo')}</Button>}>
              {t('Não foi possível falar com o {source}. Verifique a conexão.', { source: sourceLabel })}
            </EmptyState>
          ) : !results.loading && data && data.hits.length === 0 ? (
            <EmptyState
              icon={<Search />}
              title={t('Nada encontrado')}
              action={
                <Button
                  variant="secondary"
                  onClick={() => {
                    setQ('')
                    setCats([])
                  }}
                >
                  {t('Limpar filtros')}
                </Button>
              }
            >
              {t('Tente outra busca ou menos filtros.')}
            </EmptyState>
          ) : (
            <div className="grid grid-cols-[repeat(auto-fill,minmax(300px,1fr))] gap-4">
            <AnimatePresence mode="popLayout" initial={false}>
              {(data?.hits ?? []).map((r, i) => (
                <motion.article
                  key={r.id}
                  layout
                  initial={{ opacity: 0, y: 8 }}
                  animate={{ opacity: results.loading ? 0.5 : 1, y: 0, transition: { delay: i * 0.02 } }}
                  exit={{ opacity: 0, scale: 0.98 }}
                  className="flex flex-col gap-3 rounded-xl border border-border bg-card p-4 transition-colors hover:border-border-2"
                >
                  <div className="flex items-center gap-3">
                    <Link to={`/descobrir/${r.id}`} aria-label={t('Ver {name}', { name: r.title })} className="shrink-0">
                      <ProjectIcon url={r.iconUrl} className="size-12" />
                    </Link>
                    <div className="flex min-w-0 flex-col">
                      <Link to={`/descobrir/${r.id}`} className="truncate text-base font-semibold hover:underline">
                        {r.title}
                      </Link>
                      <span className="truncate text-xs text-muted-foreground">{t('por {author}', { author: r.author })}</span>
                    </div>
                  </div>
                  <div className="flex min-w-0 flex-1 flex-col gap-2">
                    <p className="line-clamp-2 text-sm text-muted-foreground">{r.description}</p>
                    <div className="flex flex-wrap items-center gap-1.5">
                      {r.categories.slice(0, 4).map((c) => (
                        <Badge key={c} tone="primary">
                          {categoryLabel(c)}
                        </Badge>
                      ))}
                      <span className="font-mono text-2xs text-muted-2">
                        {t('{n} downloads', { n: formatCount(r.downloads) })}
                        {r.updated ? ` · ${formatDate(r.updated)}` : ''}
                      </span>
                    </div>
                  </div>
                  <div className="self-start">
                    {modpacks ? <ModpackInstallButton id={r.id} title={r.title} installed={r.installed} /> : <InstallButton id={r.id} title={r.title} installed={r.installed} />}
                  </div>
                </motion.article>
              ))}
            </AnimatePresence>
            </div>
          )}
          {results.loading && !data && (
            <div className="grid grid-cols-[repeat(auto-fill,minmax(300px,1fr))] gap-4">
              {[0, 1, 2, 3, 4, 5].map((i) => <div key={i} className="h-48 animate-pulse rounded-xl bg-card" />)}
            </div>
          )}
          {pages > 1 && (
            <nav aria-label={t('Páginas')} className="flex items-center justify-center gap-2 pt-2">
              <Button variant="secondary" size="icon" aria-label={t('Página anterior')} disabled={offset === 0 || results.loading} onClick={() => setOffset((o) => Math.max(0, o - data!.pageSize))}>
                <ChevronLeft />
              </Button>
              <span className="font-mono text-xs text-muted-foreground">
                {t('{page} de {pages}', { page, pages: pages.toLocaleString(locale()) })}
              </span>
              <Button variant="secondary" size="icon" aria-label={t('Próxima página')} disabled={page >= pages || results.loading} onClick={() => setOffset((o) => o + data!.pageSize)}>
                <ChevronRight />
              </Button>
            </nav>
          )}
        </div>
      </div>
    </Page>
  )
}
