import { ArrowLeft, ChevronRight, Copy, FolderOpen, Image, Lock, Package, Pencil, Plus, RefreshCw, Search, Send, Share2, Trash2, Upload, Wrench, FileUp, Loader2 } from 'lucide-react'
import { AnimatePresence, motion } from 'motion/react'
import { Dialog as DialogPrimitive } from 'radix-ui'
import { useEffect, useRef, useState } from 'react'
import { Link, Navigate, useSearchParams } from 'react-router'
import { toast } from 'sonner'
import { backend, type AdditionsInclude, type ContentFile, type ContentType, type PackMod, type ProfileInfo, type ServerInfo } from '@/backend'
import { ShareLogButton } from '@/components/shared/share-log-button'
import { Card, EmptyState } from '@/components/shared/page'
import { PlayButton } from '@/components/shared/play-button'
import { ProfileIcon, profileIcons, profileLabel } from '@/components/shared/profile-icon'
import { artNotice, hasRealArt, ServerArt } from '@/components/shared/server-art'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { DialogContent } from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { Select } from '@/components/ui/select'
import { Switch } from '@/components/ui/switch'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { Tooltip } from '@/components/ui/tooltip'
import { t, tn } from '@/i18n'
import { forgetInstalls } from '@/lib/install'
import { useAsync } from '@/lib/use-async'
import { cn } from '@/lib/utils'
import { anyBusy, countsText, useLauncher, useProfile, useServer } from '@/store/launcher'
import { Checkbox } from '@/components/ui/checkbox'
import { InstancePage } from './instance'

// O launcher é exclusivo do Oblyvium: não cria perfis nem instala modpacks. O jogador
// pode adicionar mods, resource packs e shaders do Modrinth ao perfil (o que a staff
// bloquear é desligado antes de abrir o jogo) e ligar ou desligar os mods opcionais do servidor.

export const kinds: { id: ContentType; label: string }[] = [
  { id: 'mod', label: 'Mods' },
  { id: 'resourcepack', label: 'Resource packs' },
  { id: 'shader', label: 'Shaders' },
]

function ContentIcon({ file }: { file: ContentFile }) {
  const [failed, setFailed] = useState(false)
  if (file.iconUrl && !failed) return <img src={file.iconUrl} alt="" onError={() => setFailed(true)} className="size-8 shrink-0 rounded-md bg-surface-2 object-cover" />
  return (
    <span className="grid size-8 shrink-0 place-items-center rounded-md bg-surface-2 text-muted-2" aria-hidden>
      <Package className="size-4" />
    </span>
  )
}

export function ContentTable({ serverId, profileId, type, loaderless, instance = false }: { serverId: string; profileId: string; type: ContentType; loaderless: boolean; instance?: boolean }) {
  const rev = useLauncher((s) => s.contentRev)
  const showError = useLauncher((s) => s.showError)
  const confirm = useLauncher((s) => s.confirm)
  const locked = useLauncher((s) => anyBusy(s))
  const { data, loading, reload } = useAsync(() => backend().listContent(serverId, profileId, type), [serverId, profileId, type, rev])
  const [q, setQ] = useState('')
  const [working, setWorking] = useState<string | null>(null)
  const items = data ?? []
  const shown = items.filter((i) => i.title.toLowerCase().includes(q.toLowerCase()) || i.fileName.toLowerCase().includes(q.toLowerCase()))
  const updates = items.filter((i) => i.update)

  const run = async (key: string, fn: () => Promise<void>, ok?: string) => {
    setWorking(key)
    try {
      await fn()
      if (ok) toast.success(ok)
    } catch (err) {
      showError(err)
    } finally {
      setWorking(null)
      reload()
    }
  }

  const updateAll = () =>
    run('*', async () => {
      for (const f of updates) await backend().updateContent(serverId, profileId, type, f.fileName, f.update!.id)
    }, tn(updates.length, '{n} item atualizado', '{n} itens atualizados'))

  const remove = async (f: ContentFile) => {
    const ok = await confirm({ title: t('Remover {name}?', { name: f.title }), body: t('O arquivo vai para a lixeira do sistema.'), confirm: t('Remover'), tone: 'danger' })
    if (ok) run(f.fileName, () => backend().removeContent(serverId, profileId, type, f.fileName).then(forgetInstalls), t('{name} removido', { name: f.title }))
  }

  const upload = () =>
    run('upload', async () => {
      const n = await backend().uploadContent(serverId, profileId, type)
      if (n > 0) toast.success(tn(n, '{n} arquivo adicionado', '{n} arquivos adicionados'))
    })

  if (type === 'mod' && loaderless) {
    return instance ? (
      <EmptyState icon={<Package />} title={t('Modpack sem loader')}>
        {t('Este modpack é vanilla, então não aceita mods. Troque para Fabric ou Forge nas configurações, ou use resource packs e shaders.')}
      </EmptyState>
    ) : (
      <EmptyState icon={<Package />} title={t('Servidor sem mods')}>
        {t('Este servidor roda Minecraft sem loader, então não aceita mods. Resource packs e shaders continuam disponíveis.')}
      </EmptyState>
    )
  }

  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <label className="relative">
          <span className="sr-only">{t('Filtrar')}</span>
          <Search className="pointer-events-none absolute left-2.5 top-1/2 size-4 -translate-y-1/2 text-muted-2" />
          <Input value={q} onChange={(e) => setQ(e.target.value)} placeholder={t('Filtrar…')} className="w-60 pl-8" />
        </label>
        <span className="font-mono text-2xs text-muted-2">
          {t('{on} de {n} ativos', { on: items.filter((i) => i.enabled).length, n: items.length })}
        </span>
        <div className="flex-1" />
        <Tooltip content={t('Abrir pasta')} side="top">
          <Button variant="secondary" size="icon" aria-label={t('Abrir pasta')} onClick={() => backend().openContentFolder(serverId, profileId, type)}>
            <FolderOpen />
          </Button>
        </Tooltip>
        {instance && (
          <Button variant="secondary" onClick={upload} disabled={working != null || locked}>
            <Upload /> {t('Enviar arquivos')}
          </Button>
        )}
        {updates.length > 0 && (
          <Button variant="secondary" onClick={updateAll} disabled={working != null || locked} className="border-warning-line text-warning-fg">
            <RefreshCw className={cn(working === '*' && 'animate-spin')} /> {t('Atualizar tudo ({n})', { n: updates.length })}
          </Button>
        )}
        <Button asChild>
          <Link to={`/descobrir?tipo=${type}`}>
            <Plus /> {type === 'mod' ? t('Adicionar mods') : type === 'shader' ? t('Adicionar shaders') : t('Adicionar resource packs')}
          </Link>
        </Button>
      </div>
      <Card className="overflow-x-auto">
        <table className="w-full min-w-[600px] text-sm">
          <thead className="bg-surface-2 font-mono text-2xs uppercase tracking-wider text-muted-2">
            <tr>
              <th className="w-14 px-3 py-2 text-left font-medium">{type === 'shader' ? t('Em uso') : t('Ativo')}</th>
              <th className="px-3 py-2 text-left font-medium">{t('Nome')}</th>
              <th className="px-3 py-2 text-left font-medium">{t('Versão')}</th>
              <th className="w-24 px-3 py-2 text-right font-medium">{t('Ações')}</th>
            </tr>
          </thead>
          <tbody>
            <AnimatePresence initial={false}>
              {shown.map((f) => (
                <motion.tr key={f.fileName} layout initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0, x: 24 }} className={cn('border-t border-border', !f.enabled && 'opacity-60')}>
                  <td className="px-3 py-2">
                    <Switch
                      checked={f.enabled}
                      disabled={working != null || locked}
                      aria-label={type === 'shader' ? t('Usar {name}', { name: f.title }) : t('Ativar {name}', { name: f.title })}
                      onCheckedChange={(v) => run(f.fileName, () => backend().setContentEnabled(serverId, profileId, type, f.fileName, v))}
                    />
                  </td>
                  <td className="px-3 py-2">
                    <div className="flex items-center gap-2.5">
                      <ContentIcon file={f} />
                      <div className="flex min-w-0 flex-col">
                        {f.projectId ? (
                          <Link to={`/descobrir/${f.projectId}`} className="truncate font-medium hover:underline">
                            {f.title}
                          </Link>
                        ) : (
                          <span className="truncate font-medium">{f.title}</span>
                        )}
                        <span className="truncate font-mono text-2xs text-muted-2">{f.fileName}</span>
                      </div>
                    </div>
                  </td>
                  <td className="px-3 py-2 font-mono text-xs">
                    {f.version ?? '—'}
                    {f.update && <span className="ml-2 text-warning-fg">→ {f.update.number}</span>}
                  </td>
                  <td className="px-3 py-2">
                    <div className="flex justify-end gap-1">
                      {f.update && (
                        <Tooltip content={t('Atualizar para {v}', { v: f.update.number })} side="top">
                          <Button
                            variant="ghost"
                            size="icon-sm"
                            disabled={working != null || locked}
                            aria-label={t('Atualizar {name}', { name: f.title })}
                            onClick={() => run(f.fileName, () => backend().updateContent(serverId, profileId, type, f.fileName, f.update!.id), t('{name} atualizado', { name: f.title }))}
                          >
                            <RefreshCw className={cn(working === f.fileName && 'animate-spin')} />
                          </Button>
                        </Tooltip>
                      )}
                      <Tooltip content={t('Remover')} side="top">
                        <Button variant="ghost" size="icon-sm" disabled={working != null || locked} aria-label={t('Remover {name}', { name: f.title })} className="text-danger-fg" onClick={() => remove(f)}>
                          <Trash2 />
                        </Button>
                      </Tooltip>
                    </div>
                  </td>
                </motion.tr>
              ))}
            </AnimatePresence>
          </tbody>
        </table>
        {loading && items.length === 0 ? (
          <div className="flex flex-col gap-2 p-3" aria-label={t('Carregando')}>
            {[0, 1, 2].map((i) => (
              <div key={i} className="h-10 animate-pulse rounded-md bg-surface-2" />
            ))}
          </div>
        ) : (
          shown.length === 0 && (
            <p className="px-4 py-8 text-center text-sm text-muted-foreground">
              {items.length === 0 ? (instance ? t('Nada instalado neste modpack ainda. Procure no Modrinth ou no CurseForge pelo botão de adicionar, ou envie arquivos seus.') : t('Nada instalado neste perfil ainda. Procure no Modrinth ou no CurseForge pelo botão de adicionar.')) : t('Nada encontrado.')}
            </p>
          )
        )}
      </Card>
      {type === 'mod' && !instance && <p className="text-xs text-muted-foreground">{t('Mods que a staff bloquear são desativados sozinhos antes de abrir o jogo.')}</p>}
    </div>
  )
}

type PackEntry = { mod: PackMod; depth: number; parentOn: boolean }
type PackShow = 'all' | 'opt' | 'req'

function packEntries(list: PackMod[], q: string, show: PackShow, depth = 0, parentOn = true): PackEntry[] {
  return list.flatMap((m) => {
    const kids = packEntries(m.children, q, show, depth + 1, (m.enabled && parentOn) || m.required)
    const fits = m.name.toLowerCase().includes(q) && (show === 'all' || (show === 'req') === m.required)
    return fits || kids.length > 0 ? [{ mod: m, depth, parentOn }, ...kids] : []
  })
}

const panelKey = (id: string) => `oblyvium.perfil.painel.${id}`

function Panel({ id, title, count, actions, children }: { id: string; title: string; count: number; actions?: React.ReactNode; children: React.ReactNode }) {
  const [open, setOpen] = useState(() => localStorage.getItem(panelKey(id)) !== 'fechado')
  const toggle = () => {
    localStorage.setItem(panelKey(id), open ? 'fechado' : 'aberto')
    setOpen(!open)
  }
  return (
    <Card className={cn('flex flex-col overflow-hidden', open && 'min-h-[520px]')}>
      <div className={cn('flex min-h-12 flex-wrap items-center gap-2.5 bg-surface-2 px-3 py-2', open && 'border-b border-border')}>
        <button
          type="button"
          onClick={toggle}
          aria-expanded={open}
          aria-label={open ? t('Recolher {name}', { name: title }) : t('Expandir {name}', { name: title })}
          className="grid cursor-pointer place-items-center rounded-sm p-0.5 text-muted-foreground hover:text-foreground"
        >
          <ChevronRight className={cn('size-4 transition-transform duration-(--dur-base)', open && 'rotate-90')} />
        </button>
        <h2 className="flex items-baseline gap-2 whitespace-nowrap text-sm font-semibold">
          {title} <span className="font-mono text-2xs font-normal text-muted-2">{count}</span>
        </h2>
        <div className="flex-1" />
        {open && actions}
      </div>
      {open && children}
    </Card>
  )
}

function PanelSearch({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  return (
    <label className="relative min-w-36 max-w-72 flex-1">
      <span className="sr-only">{t('Filtrar')}</span>
      <Search className="pointer-events-none absolute left-2.5 top-1/2 size-4 -translate-y-1/2 text-muted-2" />
      <Input value={value} onChange={(e) => onChange(e.target.value)} placeholder={t('Filtrar…')} className="w-full pl-8" />
    </label>
  )
}

function RowIcon() {
  return (
    <span className="grid size-9 shrink-0 place-items-center rounded-md bg-surface-2 text-muted-2" aria-hidden>
      <Package className="size-4" />
    </span>
  )
}

function RequiredBadge() {
  return (
    <Badge>
      <Lock /> {t('obrigatório')}
    </Badge>
  )
}

function PackModRow({ entry, onToggle, locked }: { entry: PackEntry; onToggle: (m: PackMod, v: boolean) => void; locked: boolean }) {
  const { mod, depth, parentOn } = entry
  const on = mod.enabled && parentOn
  return (
    <li className={cn('flex items-center gap-3 border-t border-border py-2.5 pr-3 first:border-t-0', !mod.available && 'opacity-50')} style={{ paddingLeft: 12 + depth * 36 }}>
      <RowIcon />
      <span className={cn('flex min-w-0 flex-1 items-baseline gap-2', !on && !mod.required && 'opacity-60')}>
        <span className="truncate text-sm font-semibold">{mod.name}</span>
        {mod.version && <span className="shrink-0 font-mono text-2xs text-muted-2">v{mod.version}</span>}
      </span>
      {mod.required ? <RequiredBadge /> : !mod.available ? <Badge tone="warning">{t('indisponível')}</Badge> : <Badge tone="primary">{t('opcional')}</Badge>}
      {!mod.required && <Switch checked={mod.enabled} disabled={!mod.available || !parentOn || locked} onCheckedChange={(v) => onToggle(mod, v)} aria-label={mod.name} />}
    </li>
  )
}

function PackPanel({ serverId, profileId, type }: { serverId: string; profileId: string; type: ContentType }) {
  const [rev, setRev] = useState(0)
  const [q, setQ] = useState('')
  const [show, setShow] = useState<PackShow>('all')
  const locked = useLauncher((s) => anyBusy(s))
  void rev
  const mods = type === 'mod' ? backend().packMods(serverId, profileId) : []
  const all = packEntries(mods, '', 'all')
  const active = all.filter((e) => e.mod.required || (e.mod.enabled && e.parentOn)).length
  const shown = packEntries(mods, q.toLowerCase(), show)
  const toggle = (m: PackMod, v: boolean) => {
    backend().setPackModEnabled(serverId, profileId, m.path, v)
    setRev((r) => r + 1)
  }

  if (type === 'resourcepack') {
    return (
      <Panel id="oblyvium" title="Oblyvium" count={1}>
        <ul>
          <li className="flex items-center gap-3 px-3 py-2.5">
            <RowIcon />
            <span className="flex min-w-0 flex-1 flex-col">
              <span className="truncate text-sm font-semibold">{t('Texturas do Oblyvium')}</span>
              <span className="truncate text-xs text-muted-foreground">{t('Baixadas e conferidas sempre que você joga.')}</span>
            </span>
            <RequiredBadge />
          </li>
        </ul>
      </Panel>
    )
  }

  return (
    <Panel id="oblyvium" title="Oblyvium" count={all.length}>
      {type === 'shader' ? (
        <EmptyState icon={<Lock />} title={t('O servidor não envia shaders')} />
      ) : mods.length === 0 ? (
        <EmptyState icon={<Package />} title={t('Sem mods no pacote')}>
          {t('Este servidor não distribui mods próprios.')}
        </EmptyState>
      ) : (
        <>
          <div className="flex flex-wrap items-center gap-2 border-b border-border px-3 py-2.5">
            <PanelSearch value={q} onChange={setQ} />
            <span className="whitespace-nowrap font-mono text-2xs text-muted-2">{t('{on} de {n} ativos', { on: active, n: all.length })}</span>
            <div className="flex-1" />
            <Select
              aria-label={t('Mostrar')}
              value={show}
              onValueChange={(v) => setShow(v as PackShow)}
              className="w-44"
              options={[
                { value: 'all', label: t('Todos') },
                { value: 'opt', label: t('Só opcionais') },
                { value: 'req', label: t('Só obrigatórios') },
              ]}
            />
          </div>
          {shown.length === 0 ? (
            <p className="px-4 py-8 text-center text-sm text-muted-foreground">{t('Nada encontrado.')}</p>
          ) : (
            <ul>
              {shown.map((e) => (
                <PackModRow key={e.mod.path.join('/')} entry={e} onToggle={toggle} locked={locked} />
              ))}
            </ul>
          )}
        </>
      )}
    </Panel>
  )
}

function UserPanel({ serverId, profileId, type, loaderless }: { serverId: string; profileId: string; type: ContentType; loaderless: boolean }) {
  const rev = useLauncher((s) => s.contentRev)
  const showError = useLauncher((s) => s.showError)
  const confirm = useLauncher((s) => s.confirm)
  const locked = useLauncher((s) => anyBusy(s))
  const { data, loading, reload } = useAsync(() => backend().listContent(serverId, profileId, type), [serverId, profileId, type, rev])
  const [q, setQ] = useState('')
  const [working, setWorking] = useState<string | null>(null)
  const items = data ?? []
  const shown = items.filter((i) => i.title.toLowerCase().includes(q.toLowerCase()) || i.fileName.toLowerCase().includes(q.toLowerCase()))
  const updates = items.filter((i) => i.update)
  const ext = type === 'mod' ? '.jar' : '.zip'

  const run = async (key: string, fn: () => Promise<void>, ok?: string) => {
    setWorking(key)
    try {
      await fn()
      if (ok) toast.success(ok)
    } catch (err) {
      showError(err)
    } finally {
      setWorking(null)
      reload()
    }
  }

  const updateAll = () =>
    run('*', async () => {
      for (const f of updates) await backend().updateContent(serverId, profileId, type, f.fileName, f.update!.id)
    }, tn(updates.length, '{n} item atualizado', '{n} itens atualizados'))

  const remove = async (f: ContentFile) => {
    const ok = await confirm({ title: t('Remover {name}?', { name: f.title }), body: t('O arquivo vai para a lixeira do sistema.'), confirm: t('Remover'), tone: 'danger' })
    if (ok) run(f.fileName, () => backend().removeContent(serverId, profileId, type, f.fileName), t('{name} removido', { name: f.title }))
  }

  const addPaths = (all: string[]) => {
    const paths = all.filter((p) => p.toLowerCase().endsWith(ext))
    if (paths.length === 0) {
      toast.warning(t('Solte arquivos {ext}', { ext }))
      return
    }
    if (locked || working != null) {
      toast.warning(t('Espere o jogo fechar para adicionar arquivos.'))
      return
    }
    run('drop', async () => {
      const n = await backend().addContentFiles(serverId, profileId, type, paths)
      toast.success(tn(n, '{n} arquivo adicionado', '{n} arquivos adicionados'))
    })
  }
  const drop = (e: React.DragEvent) => {
    e.preventDefault()
    addPaths(Array.from(e.dataTransfer.files).map((f) => backend().pathForFile(f) || f.name))
  }
  // No Tauri o arquivo não chega pelo drop do HTML: o app-shell acha esta área pela posição e manda os caminhos.
  const zone = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const el = zone.current
    const h = (e: Event) => addPaths((e as CustomEvent<string[]>).detail)
    el?.addEventListener('content-drop', h)
    return () => el?.removeEventListener('content-drop', h)
  }) // sem dependências: a área some quando o modpack não aceita mods e volta ao trocar

  const title = type === 'mod' ? t('Seus mods') : type === 'shader' ? t('Seus shaders') : t('Seus resource packs')
  if (type === 'mod' && loaderless) {
    return (
      <Panel id="usuario" title={title} count={0}>
        <EmptyState icon={<Package />} title={t('Servidor sem mods')}>
          {t('Este servidor roda Minecraft sem loader, então não aceita mods. Resource packs e shaders continuam disponíveis.')}
        </EmptyState>
      </Panel>
    )
  }

  return (
    <Panel
      id="usuario"
      title={title}
      count={items.length}
      actions={
        <>
          {updates.length > 0 && (
            <Button variant="secondary" size="sm" onClick={updateAll} disabled={working != null || locked} className="border-warning-line text-warning-fg">
              <RefreshCw className={cn(working === '*' && 'animate-spin')} /> {t('Atualizar tudo ({n})', { n: updates.length })}
            </Button>
          )}
          <Button asChild size="sm">
            <Link to={`/descobrir?tipo=${type}`}>
              <Plus /> {type === 'mod' ? t('Adicionar mods') : type === 'shader' ? t('Adicionar shaders') : t('Adicionar resource packs')}
            </Link>
          </Button>
        </>
      }
    >
      <div className="flex flex-wrap items-center gap-2 border-b border-border px-3 py-2.5">
        <PanelSearch value={q} onChange={setQ} />
        <span className="whitespace-nowrap font-mono text-2xs text-muted-2">{t('{on} de {n} ativos', { on: items.filter((i) => i.enabled).length, n: items.length })}</span>
      </div>
      <div className="flex-1">
        {loading && items.length === 0 ? (
          <div className="flex flex-col gap-2 p-3" aria-label={t('Carregando')}>
            {[0, 1, 2].map((i) => (
              <div key={i} className="h-10 animate-pulse rounded-md bg-surface-2" />
            ))}
          </div>
        ) : shown.length === 0 ? (
          <p className="px-4 py-8 text-center text-sm text-muted-foreground">{items.length === 0 ? t('Nada instalado neste perfil ainda. Procure no Modrinth ou no CurseForge pelo botão de adicionar.') : t('Nada encontrado.')}</p>
        ) : (
          <ul>
            <AnimatePresence initial={false}>
              {shown.map((f) => (
                <motion.li key={f.fileName} layout initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0, x: 24 }} className="flex items-center gap-3 border-t border-border px-3 py-2.5 first:border-t-0">
                  <span className={cn('flex min-w-0 flex-1 items-center gap-3', !f.enabled && 'opacity-60')}>
                    <ContentIcon file={f} />
                    <span className="flex min-w-0 flex-col">
                      <span className="flex min-w-0 items-baseline gap-2">
                        {f.projectId ? (
                          <Link to={`/descobrir/${f.projectId}`} className="truncate text-sm font-semibold hover:underline">
                            {f.title}
                          </Link>
                        ) : (
                          <span className="truncate text-sm font-semibold">{f.title}</span>
                        )}
                        {f.version && <span className="shrink-0 font-mono text-2xs text-muted-2">{f.version}</span>}
                        {f.update && <span className="shrink-0 font-mono text-2xs text-warning-fg">→ {f.update.number}</span>}
                      </span>
                      <span className="truncate font-mono text-2xs text-muted-2">{f.fileName}</span>
                    </span>
                  </span>
                  <span className="flex items-center gap-1">
                    {f.update && (
                      <Tooltip content={t('Atualizar para {v}', { v: f.update.number })} side="top">
                        <Button
                          variant="ghost"
                          size="icon-sm"
                          disabled={working != null || locked}
                          aria-label={t('Atualizar {name}', { name: f.title })}
                          className="text-warning-fg"
                          onClick={() => run(f.fileName, () => backend().updateContent(serverId, profileId, type, f.fileName, f.update!.id), t('{name} atualizado', { name: f.title }))}
                        >
                          <RefreshCw className={cn(working === f.fileName && 'animate-spin')} />
                        </Button>
                      </Tooltip>
                    )}
                    <Tooltip content={t('Remover')} side="top">
                      <Button variant="ghost" size="icon-sm" disabled={working != null || locked} aria-label={t('Remover {name}', { name: f.title })} className="text-danger-fg" onClick={() => remove(f)}>
                        <Trash2 />
                      </Button>
                    </Tooltip>
                    <Switch
                      checked={f.enabled}
                      disabled={working != null || locked}
                      aria-label={type === 'shader' ? t('Usar {name}', { name: f.title }) : t('Ativar {name}', { name: f.title })}
                      onCheckedChange={(v) => run(f.fileName, () => backend().setContentEnabled(serverId, profileId, type, f.fileName, v))}
                    />
                  </span>
                </motion.li>
              ))}
            </AnimatePresence>
          </ul>
        )}
      </div>
      <div ref={zone} data-content-drop onDragOver={(e) => e.preventDefault()} onDrop={drop} className="m-3 rounded-md border border-dashed border-border-2 p-3.5 text-center text-xs text-muted-2">
        {working === 'drop' ? <Loader2 className="mx-auto size-4 animate-spin" /> : t('Arraste arquivos {ext} para cá para adicionar', { ext })}
      </div>
    </Panel>
  )
}

export function Screenshots({ serverId, profileId }: { serverId: string; profileId: string }) {
  const { data, loading } = useAsync(() => backend().screenshots(serverId, profileId), [serverId, profileId])
  const [open, setOpen] = useState<{ name: string; url: string } | null>(null)
  if (!loading && (data ?? []).length === 0) {
    return (
      <EmptyState
        icon={<Image />}
        title={t('Nenhuma captura ainda')}
        action={
          <Button variant="secondary" onClick={() => backend().openGameFolder(serverId, profileId, 'screenshots')}>
            <FolderOpen /> {t('Abrir pasta')}
          </Button>
        }
      >
        {t('Aperte F2 dentro do jogo para tirar uma captura de tela.')}
      </EmptyState>
    )
  }
  return (
    <div className="flex flex-col gap-3">
      <div className="flex justify-end">
        <Button variant="secondary" onClick={() => backend().openGameFolder(serverId, profileId, 'screenshots')}>
          <FolderOpen /> {t('Abrir pasta')}
        </Button>
      </div>
      <div className="grid grid-cols-[repeat(auto-fill,minmax(200px,1fr))] gap-3">
        {(data ?? []).map((s) => (
          <motion.button key={s.name} type="button" whileHover={{ scale: 1.02 }} onClick={() => setOpen(s)} className="cursor-zoom-in overflow-hidden rounded-lg border border-border bg-card text-left">
            <img src={s.url} alt="" loading="lazy" className="aspect-video w-full object-cover" />
            <span className="block truncate px-2.5 py-1.5 font-mono text-2xs text-muted-2">{s.name}</span>
          </motion.button>
        ))}
      </div>
      <DialogPrimitive.Root open={open != null} onOpenChange={(o) => !o && setOpen(null)}>
        {open && (
          <DialogContent title={open.name} className="max-w-5xl">
            <img src={open.url} alt={open.name} className="w-full rounded-md" />
          </DialogContent>
        )}
      </DialogPrimitive.Root>
    </div>
  )
}

export function Logs({ serverId, profileId, report = false }: { serverId: string; profileId: string; report?: boolean }) {
  const reportLog = useLauncher((s) => s.reportLog)
  const [reporting, setReporting] = useState(false)
  const sendReport = async () => {
    setReporting(true)
    await reportLog(serverId, profileId)
    setReporting(false)
  }
  const { data, loading, reload } = useAsync(() => backend().latestLog(serverId, profileId), [serverId, profileId])
  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <span className="font-mono text-xs text-muted-foreground">{t('logs/latest.log · últimas 400 linhas')}</span>
        <div className="flex-1" />
        <Button variant="secondary" onClick={reload}>
          <RefreshCw className={cn(loading && 'animate-spin')} /> {t('Recarregar')}
        </Button>
        <Button
          variant="secondary"
          disabled={!data}
          onClick={() => {
            void navigator.clipboard.writeText(data ?? '')
            toast.success(t('Log copiado'))
          }}
        >
          <Copy /> {t('Copiar')}
        </Button>
        {data && <ShareLogButton text={() => data} />}
        <Button variant="secondary" onClick={() => backend().openGameFolder(serverId, profileId, 'logs')}>
          <FolderOpen /> {t('Abrir pasta')}
        </Button>
        {report && (
          <Button onClick={sendReport} disabled={!data || reporting}>
            <Send /> {t('Enviar relatório')}
          </Button>
        )}
      </div>
      <pre className="max-h-[60vh] overflow-auto rounded-lg border border-border bg-sidebar p-4 font-mono text-xs leading-relaxed text-muted-foreground">
        {data
          ? data.split('\n').map((line, i) => (
              <span key={i} className={cn('block', /\/(ERROR|FATAL)\]/.test(line) ? 'text-danger-fg' : /\/WARN\]/.test(line) && 'text-warning-fg')}>
                {line || ' '}
              </span>
            ))
          : loading
            ? t('Carregando…')
            : t('Nenhum log ainda. Ele aparece depois que o jogo abrir uma vez com este perfil.')}

      </pre>
    </div>
  )
}

const additionOptions: { key: keyof AdditionsInclude; label: string; hint: string }[] = [
  { key: 'mods', label: 'Mods que você adicionou', hint: 'Os do Modrinth vão como link; os outros vão dentro do arquivo.' },
  { key: 'resourcepacks', label: 'Resource packs', hint: 'Texturas da pasta resourcepacks.' },
  { key: 'shaders', label: 'Shaders', hint: 'Pacotes da pasta shaderpacks.' },
  { key: 'configs', label: 'Configs dos mods', hint: 'A pasta config inteira.' },
  { key: 'options', label: 'Opções do jogo', hint: 'options.txt: vídeo, som e teclas. Substitui as do amigo.' },
]

function ShareAdditions({ serverId, profileId }: { serverId: string; profileId: string }) {
  const [include, setInclude] = useState<AdditionsInclude>({ mods: true, resourcepacks: true, shaders: true, configs: false, options: false })
  const [busy, setBusy] = useState(false)
  const showError = useLauncher((s) => s.showError)
  const importAdditions = useLauncher((s) => s.importAdditions)
  const locked = useLauncher((s) => anyBusy(s))
  const any = Object.values(include).some(Boolean)
  const exportNow = async () => {
    setBusy(true)
    try {
      const res = await backend().exportAdditions(serverId, profileId, include)
      if (res) toast.success(t('Adições exportadas'), { description: countsText(res.counts), action: { label: t('Mostrar'), onClick: () => backend().showFile(res.file) } })
    } catch (err) {
      showError(err)
    } finally {
      setBusy(false)
    }
  }
  return (
    <div className="grid items-start gap-3 lg:grid-cols-2">
      <Card className="flex flex-col gap-4 p-4">
        <div className="flex flex-col gap-1">
          <h3 className="text-sm font-semibold">{t('Compartilhar suas adições')}</h3>
          <p className="text-xs text-muted-foreground">{t('Gera um arquivo .oblyvium com o que você pôs neste modpack, sem os mods obrigatórios. Seu amigo arrasta o arquivo para o launcher e tudo entra no modpack oficial dele.')}</p>
        </div>
        <div className="flex flex-col gap-2.5">
          {additionOptions.map((o) => (
            <label key={o.key} className="flex items-start gap-2.5 text-sm">
              <Checkbox className="mt-0.5" checked={include[o.key]} onCheckedChange={(v) => setInclude((s) => ({ ...s, [o.key]: v === true }))} />
              <span className="flex flex-col">
                {t(o.label)}
                <span className="text-xs text-muted-foreground">{t(o.hint)}</span>
              </span>
            </label>
          ))}
        </div>
        <div>
          <Button onClick={exportNow} disabled={!any || busy}>
            {busy ? <Loader2 className="animate-spin" /> : <Share2 />} {t('Exportar adições')}
          </Button>
        </div>
      </Card>
      <Card className="flex flex-col gap-4 p-4">
        <div className="flex flex-col gap-1">
          <h3 className="text-sm font-semibold">{t('Receber adições de um amigo')}</h3>
          <p className="text-xs text-muted-foreground">{t('Escolha o arquivo .oblyvium, ou arraste ele para qualquer lugar do launcher. Ele entra no perfil atual do modpack para o qual foi feito.')}</p>
        </div>
        <div>
          <Button variant="secondary" onClick={() => void importAdditions()} disabled={locked}>
            <FileUp /> {t('Importar adições')}
          </Button>
        </div>
      </Card>
    </div>
  )
}

/** Os dados técnicos do servidor, que saíram do Início. */
function ServerCard({ server }: { server: ServerInfo }) {
  const { data, loading } = useAsync(() => backend().serverStatus(server.id), [server.id])
  const facts = [
    [t('Endereço'), server.address ?? '—'],
    [t('Resposta'), data ? `${data.pingMs} ms` : loading ? '…' : '—'],
    [t('Renderizador'), server.group],
    [t('Pacote'), server.version ? `v${server.version}` : '—'],
  ]
  return (
    <Card className="flex flex-col gap-2 p-4">
      <h3 className="text-sm font-semibold">{t('Servidor')}</h3>
      <dl>
        {facts.map(([label, value]) => (
          <div key={label} className="flex items-baseline justify-between gap-3 border-t border-border py-2 text-xs first:border-t-0">
            <dt className="text-muted-foreground">{label}</dt>
            <dd className="min-w-0 break-all text-right font-mono">{value}</dd>
          </div>
        ))}
      </dl>
    </Card>
  )
}

function JavaCard({ serverId, profileId }: { serverId: string; profileId: string }) {
  const ps = backend().profileSettings(serverId, profileId)

  return (
    <Card className="flex flex-col gap-4 p-4">
      <div className="flex flex-col gap-1">
        <h3 className="text-sm font-semibold">Java</h3>
        <p className="text-xs text-muted-foreground">{t('Cada versão do Minecraft pede um Java diferente, então ele fica por servidor. O launcher baixa e usa o próprio Java.')}</p>
      </div>
      <div className="flex flex-col gap-1.5 text-sm">
        <span className="truncate rounded-sm border border-input bg-input-fill px-2.5 py-1.5 font-mono text-xs text-muted-foreground" title={ps.javaPath ?? undefined}>
          {ps.javaPath ?? t('Baixado ao jogar')}
        </span>
        <span className="font-mono text-2xs text-muted-2">{t('Versões aceitas: {v}', { v: ps.javaSupported || '—' })}</span>
      </div>
      <p className="border-t border-border pt-3 text-xs text-muted-foreground">
        {t('Memória e tamanho da janela valem para todos os servidores.')}{' '}
        <Link to="/configuracoes?aba=jogo" className="text-primary-light hover:underline">
          {t('Abrir configurações do jogo')}
        </Link>
      </p>
    </Card>
  )
}

/** Renomear e trocar o ícone de um perfil que já existe. */
function ProfileEditor({ serverId, profile, onDone }: { serverId: string; profile: ProfileInfo; onDone: (changed: boolean) => void }) {
  const icons = [...profileIcons().entries()]
  const [name, setName] = useState(profile.name)
  const [icon, setIcon] = useState(profile.icon)
  const error = name ? backend().validateProfileName(name) : null

  const save = (e: React.FormEvent) => {
    e.preventDefault()
    if (!name.trim() || error) return
    backend().updateProfile(serverId, profile.id, { name: name.trim(), icon })
    onDone(true)
  }

  return (
    <form onSubmit={save} className="flex flex-col gap-4">
      <label className="flex flex-col gap-1.5 text-sm">
        {t('Nome')}
        <Input value={name} onChange={(e) => setName(e.target.value)} maxLength={32} autoFocus aria-invalid={!!error} />
        {error && <span className="text-xs text-danger-fg">{t(error)}</span>}
      </label>
      <fieldset className="flex flex-col gap-1.5 text-sm">
        <legend className="pb-1.5">{t('Ícone')}</legend>
        <div role="radiogroup" className="flex flex-wrap gap-1.5">
          {icons.map(([key, v]) => (
            <Tooltip key={key} content={t(v.label)} side="top">
              <button
                type="button"
                role="radio"
                aria-checked={icon === key}
                aria-label={t(v.label)}
                onClick={() => setIcon(key)}
                className={cn('grid size-9 cursor-pointer place-items-center rounded-md border transition-colors', icon === key ? 'border-primary bg-primary-soft text-primary-light' : 'border-border bg-surface-2 text-muted-foreground hover:bg-accent')}
              >
                <ProfileIcon name={key} className="size-[18px]" />
              </button>
            </Tooltip>
          ))}
        </div>
      </fieldset>
      <div className="flex justify-end gap-2">
        <Button type="button" variant="secondary" onClick={() => onDone(false)}>
          {t('Cancelar')}
        </Button>
        <Button type="submit" disabled={!name.trim() || !!error}>
          {t('Salvar')}
        </Button>
      </div>
    </form>
  )
}

function ProfileManage({ serverId, profile }: { serverId: string; profile: ProfileInfo }) {
  const [editing, setEditing] = useState(false)
  const refreshProfiles = useLauncher((s) => s.refreshProfiles)
  const selectProfile = useLauncher((s) => s.selectProfile)
  const verify = useLauncher((s) => s.verifyFiles)
  const confirm = useLauncher((s) => s.confirm)
  const showError = useLauncher((s) => s.showError)
  const locked = useLauncher((s) => anyBusy(s))

  // Perfis extras só existem para quem os criou em versões antigas; dá para apagar, não para criar.
  const remove = async () => {
    const ok = await confirm({
      title: t('Excluir o perfil {name}?', { name: profile.name }),
      body: t('A pasta do perfil (mundos, mods, capturas e configs) vai para a lixeira do sistema.'),
      confirm: t('Excluir'),
      tone: 'danger',
    })
    if (!ok) return
    try {
      await backend().removeProfile(serverId, profile.id)
      refreshProfiles()
      selectProfile(useLauncher.getState().profileId)
      toast(t('{name} excluído', { name: profile.name }))
    } catch (err) {
      showError(err)
    }
  }

  return (
    <Card className="flex flex-col gap-4 p-4">
      <h3 className="text-sm font-semibold">{t('Perfil')}</h3>
      <p className="text-xs text-muted-foreground">{t('O perfil guarda os mundos, mods extras, resource packs, shaders e configurações do jogo. Os arquivos do servidor são conferidos sempre que você joga.')}</p>
      <div className="flex flex-wrap gap-2">
        <Button variant="secondary" onClick={() => setEditing(true)} disabled={locked}>
          <Pencil /> {t('Renomear')}
        </Button>
        <Button variant="secondary" onClick={verify} disabled={locked}>
          <Wrench /> {t('Verificar arquivos')}
        </Button>
        {!profile.isDefault && (
          <Button variant="destructive" onClick={remove} disabled={locked}>
            <Trash2 /> {t('Excluir')}
          </Button>
        )}
      </div>
      <DialogPrimitive.Root open={editing} onOpenChange={setEditing}>
        {editing && (
          <DialogContent title={t('Editar perfil')}>
            <ProfileEditor
              serverId={serverId}
              profile={profile}
              onDone={(changed) => {
                setEditing(false)
                if (changed) refreshProfiles()
              }}
            />
          </DialogContent>
        )}
      </DialogPrimitive.Root>
    </Card>
  )
}

export function ProfilePage() {
  const server = useServer()
  const profile = useProfile()
  const [params, setParams] = useSearchParams()
  const [kind, setKind] = useState<ContentType>((params.get('tipo') as ContentType) ?? 'mod')

  if (!server || !profile) return <Navigate to="/" replace />
  if (server.kind === 'instance') return <InstancePage key={server.id} server={server} />
  const hasPack = server.packModCount > 0
  const aba = params.get('aba')
  const tab = aba == null || aba === 'conteudo' || aba === 'pacote' ? 'mods' : aba
  const loaderless = server.loader === 'Vanilla'

  return (
    <div className="flex flex-col">
      <div className="relative h-40 overflow-hidden">
        <ServerArt server={server} twinkle className="absolute inset-0" />
        <div className="absolute inset-0 bg-[linear-gradient(to_top,var(--background)_5%,transparent)]" aria-hidden />
        <Button variant="secondary" size="sm" asChild className="absolute left-6 top-4 bg-overlay">
          <Link to="/">
            <ArrowLeft /> {t('Início')}
          </Link>
        </Button>
        {!hasRealArt(server) && <span className="absolute right-6 top-4 rounded-sm bg-overlay px-2 py-1 text-2xs text-muted-foreground">{artNotice()}</span>}
      </div>
      <div className="mx-auto -mt-14 flex w-full max-w-[1400px] flex-col gap-5 px-6 pb-6">
        <header className="relative flex flex-wrap items-end gap-4">
          <span className="grid size-24 place-items-center rounded-lg border-2 border-primary-line bg-card text-primary-light">
            <ProfileIcon name={profile.icon} className="size-10" />
          </span>
          <div className="flex min-w-0 flex-1 flex-col gap-2">
            <span className="font-mono text-2xs uppercase tracking-wider text-muted-2">{server.name}</span>
            <h1 className="text-2xl font-bold">{profileLabel(profile)}</h1>
            <div className="flex flex-wrap gap-1.5">
              <Badge>{server.loader === 'Vanilla' ? 'Vanilla' : server.loader}</Badge>
              <Badge>Minecraft {server.mcVersion}</Badge>
              {server.version && <Badge tone="primary">{t('Pacote {v}', { v: server.version })}</Badge>}
            </div>
          </div>
          <div className="flex flex-wrap gap-2">
            <Tooltip content={t('Abrir pasta do perfil')} side="top">
              <Button variant="secondary" size="icon" className="h-12 w-16 border-b-[3px] [&_svg]:size-[22px]" aria-label={t('Abrir pasta do perfil')} onClick={() => backend().openGameFolder(server.id, profile.id)}>
                <FolderOpen />
              </Button>
            </Tooltip>
            <PlayButton />
          </div>
        </header>

        <Tabs value={tab} onValueChange={(v) => setParams({ aba: v }, { replace: true })}>
          <TabsList aria-label={t('Seções do perfil')}>
            <TabsTrigger value="mods">
              {t('Mods')} {hasPack && <span className="font-mono text-2xs opacity-70">{server.packModCount}</span>}
            </TabsTrigger>
            <TabsTrigger value="capturas">{t('Capturas')}</TabsTrigger>
            <TabsTrigger value="logs">{t('Logs')}</TabsTrigger>
            <TabsTrigger value="compartilhar">{t('Compartilhar')}</TabsTrigger>
            <TabsTrigger value="config">{t('Configurações')}</TabsTrigger>
          </TabsList>
          <TabsContent value="mods" className="flex flex-col gap-3 pt-4">
            <Tabs value={kind} onValueChange={(v) => setKind(v as ContentType)} variant="pill">
              <TabsList aria-label={t('Tipo de conteúdo')}>
                {kinds.map((k) => (
                  <TabsTrigger key={k.id} value={k.id}>
                    {t(k.label)}
                  </TabsTrigger>
                ))}
              </TabsList>
            </Tabs>
            <div className="grid items-start gap-4 xl:grid-cols-2">
              <PackPanel key={`pack-${profile.id}-${kind}`} serverId={server.id} profileId={profile.id} type={kind} />
              <UserPanel key={`usuario-${profile.id}-${kind}`} serverId={server.id} profileId={profile.id} type={kind} loaderless={loaderless} />
            </div>
          </TabsContent>
          <TabsContent value="capturas" className="pt-4">
            <Screenshots serverId={server.id} profileId={profile.id} />
          </TabsContent>
          <TabsContent value="logs" className="pt-4">
            <Logs serverId={server.id} profileId={profile.id} report />
          </TabsContent>
          <TabsContent value="compartilhar" className="pt-4">
            <ShareAdditions key={profile.id} serverId={server.id} profileId={profile.id} />
          </TabsContent>
          <TabsContent value="config" className="pt-4">
            <div className="grid items-start gap-3 lg:grid-cols-2">
              <JavaCard key={profile.id} serverId={server.id} profileId={profile.id} />
              <ProfileManage serverId={server.id} profile={profile} />
              <ServerCard server={server} />
            </div>
          </TabsContent>
        </Tabs>
      </div>
    </div>
  )
}
