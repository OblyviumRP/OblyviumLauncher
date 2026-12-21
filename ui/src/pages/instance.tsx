import { ArrowLeft, ArrowUp, Copy, File, Folder, FolderOpen, Globe, Loader2, Share2, Trash2, Wrench } from 'lucide-react'
import { useEffect, useMemo, useRef, useState } from 'react'
import { Link, useSearchParams } from 'react-router'
import { toast } from 'sonner'
import { backend, type ContentType, type LoaderId, type PackVersion, type ServerInfo } from '@/backend'
import { ImagePick } from '@/components/shared/create-instance-dialog'
import { useInstanceActions } from '@/components/shared/instance-actions'
import { useMemoryField } from '@/components/shared/memory-field'
import { PresetPicker } from '@/components/shared/preset-picker'
import { Card, EmptyState } from '@/components/shared/page'
import { PlayButton } from '@/components/shared/play-button'
import { ServerArt, ServerIcon } from '@/components/shared/server-art'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent } from '@/components/ui/dialog'
import { Checkbox } from '@/components/ui/checkbox'
import { Input } from '@/components/ui/input'
import { Progress } from '@/components/ui/progress'
import { Select } from '@/components/ui/select'
import { Switch } from '@/components/ui/switch'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { Tooltip } from '@/components/ui/tooltip'
import { t } from '@/i18n'
import { useAsync } from '@/lib/use-async'
import { lastPlayedLabel, playTimeLabel } from '@/lib/play-time'
import { cn, formatDate, formatSize } from '@/lib/utils'
import { anyBusy, useLauncher } from '@/store/launcher'
import { ContentTable, kinds, Logs, Screenshots } from './profile'

const PROFILE_ID = 'padrao'

const loaders: { id: LoaderId; label: string }[] = [
  { id: 'vanilla', label: 'Vanilla' },
  { id: 'fabric', label: 'Fabric' },
  { id: 'forge', label: 'Forge' },
  { id: 'neoforge', label: 'NeoForge' },
]

function Worlds({ id }: { id: string }) {
  const { data, loading, reload } = useAsync(() => backend().worlds(id), [id])
  const confirm = useLauncher((s) => s.confirm)
  const showError = useLauncher((s) => s.showError)
  const locked = useLauncher((s) => anyBusy(s))
  const remove = async (folder: string) => {
    const ok = await confirm({ title: t('Excluir o mundo {name}?', { name: folder }), body: t('A pasta do mundo vai para a lixeira do sistema.'), confirm: t('Excluir'), tone: 'danger' })
    if (!ok) return
    try {
      await backend().removeWorld(id, folder)
      toast(t('{name} excluído', { name: folder }))
    } catch (err) {
      showError(err)
    } finally {
      reload()
    }
  }
  if (!loading && (data ?? []).length === 0) {
    return (
      <EmptyState icon={<Globe />} title={t('Nenhum mundo ainda')} action={<Button variant="secondary" onClick={() => backend().openInstancePath(id, 'saves')}><FolderOpen /> {t('Abrir pasta')}</Button>}>
        {t('Os mundos do modo um jogador aparecem aqui depois que você criar um no jogo.')}
      </EmptyState>
    )
  }
  return (
    <div className="flex flex-col gap-3">
      <div className="flex justify-end">
        <Button variant="secondary" onClick={() => backend().openInstancePath(id, 'saves')}>
          <FolderOpen /> {t('Abrir pasta')}
        </Button>
      </div>
      <Card>
        <ul>
          {(data ?? []).map((w) => (
            <li key={w.folder} className="flex items-center gap-3 border-t border-border px-3 py-2 first:border-t-0">
              {w.iconUrl ? <img src={w.iconUrl} alt="" className="size-10 rounded-md object-cover [image-rendering:pixelated]" /> : <span className="grid size-10 place-items-center rounded-md bg-surface-2 text-muted-2"><Globe className="size-4" /></span>}
              <span className="flex min-w-0 flex-1 flex-col">
                <span className="truncate text-sm font-medium">{w.folder}</span>
                <span className="font-mono text-2xs text-muted-2">{t('Jogado em {date}', { date: formatDate(new Date(w.lastPlayed).toISOString()) })}</span>
              </span>
              <Tooltip content={t('Abrir pasta')} side="top">
                <Button variant="ghost" size="icon-sm" aria-label={t('Abrir pasta de {name}', { name: w.folder })} onClick={() => backend().openInstancePath(id, `saves/${w.folder}`)}>
                  <FolderOpen />
                </Button>
              </Tooltip>
              <Tooltip content={t('Excluir')} side="top">
                <Button variant="ghost" size="icon-sm" disabled={locked} aria-label={t('Excluir {name}', { name: w.folder })} className="text-danger-fg" onClick={() => remove(w.folder)}>
                  <Trash2 />
                </Button>
              </Tooltip>
            </li>
          ))}
        </ul>
      </Card>
    </div>
  )
}

function Files({ id }: { id: string }) {
  const [rel, setRel] = useState('')
  const { data, loading } = useAsync(() => backend().listFiles(id, rel), [id, rel])
  const parts = rel.split('/').filter(Boolean)
  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <nav aria-label={t('Pasta atual')} className="flex min-w-0 flex-1 flex-wrap items-center gap-1 font-mono text-xs">
          <button type="button" onClick={() => setRel('')} className="cursor-pointer rounded-sm px-1.5 py-0.5 text-primary-light hover:bg-accent">
            {t('jogo')}
          </button>
          {parts.map((p, i) => (
            <span key={i} className="flex items-center gap-1">
              <span className="text-muted-2">/</span>
              <button type="button" onClick={() => setRel(parts.slice(0, i + 1).join('/'))} className="cursor-pointer rounded-sm px-1.5 py-0.5 hover:bg-accent">
                {p}
              </button>
            </span>
          ))}
        </nav>
        {parts.length > 0 && (
          <Button variant="secondary" onClick={() => setRel(parts.slice(0, -1).join('/'))}>
            <ArrowUp /> {t('Voltar')}
          </Button>
        )}
        <Button variant="secondary" onClick={() => backend().openInstancePath(id, rel)}>
          <FolderOpen /> {t('Abrir no explorador')}
        </Button>
      </div>
      <Card>
        {loading && !data ? (
          <div className="flex flex-col gap-2 p-3">{[0, 1, 2].map((i) => <div key={i} className="h-8 animate-pulse rounded-md bg-surface-2" />)}</div>
        ) : (data ?? []).length === 0 ? (
          <p className="px-4 py-8 text-center text-sm text-muted-foreground">{t('Pasta vazia.')}</p>
        ) : (
          <ul>
            {(data ?? []).map((f) => (
              <li key={f.name} className="border-t border-border first:border-t-0">
                <button
                  type="button"
                  onClick={() => (f.dir ? setRel(rel ? `${rel}/${f.name}` : f.name) : backend().openInstancePath(id, rel ? `${rel}/${f.name}` : f.name))}
                  className="flex w-full cursor-pointer items-center gap-3 px-3 py-2 text-left text-sm hover:bg-accent"
                >
                  {f.dir ? <Folder className="size-4 text-primary-light" /> : <File className="size-4 text-muted-2" />}
                  <span className="min-w-0 flex-1 truncate">{f.name}</span>
                  {!f.dir && <span className="font-mono text-2xs text-muted-2">{formatSize(f.size)}</span>}
                </button>
              </li>
            ))}
          </ul>
        )}
      </Card>
    </div>
  )
}

function Share({ server }: { server: ServerInfo }) {
  const [version, setVersion] = useState('1.0.0')
  const [busy, setBusy] = useState(false)
  const showError = useLauncher((s) => s.showError)
  const run = async () => {
    setBusy(true)
    try {
      const file = await backend().exportMrpack(server.id, version.trim() || '1.0.0')
      if (file) {
        toast.success(t('Modpack exportado'), { description: file, action: { label: t('Mostrar'), onClick: () => backend().showFile(file) } })
      }
    } catch (err) {
      showError(err)
    } finally {
      setBusy(false)
    }
  }
  return (
    <Card className="flex max-w-2xl flex-col gap-4 p-4">
      <div className="flex flex-col gap-1">
        <h3 className="text-sm font-semibold">{t('Exportar como .mrpack')}</h3>
        <p className="text-xs text-muted-foreground">{t('Gera um arquivo no formato do Modrinth. Quem tiver o arquivo importa pelo botão de criar modpack, aqui ou no app do Modrinth. Mods do Modrinth vão como link; o resto (configs e arquivos enviados) vai dentro do arquivo.')}</p>
      </div>
      <label className="flex max-w-xs flex-col gap-1.5 text-sm">
        {t('Versão do modpack')}
        <Input value={version} onChange={(e) => setVersion(e.target.value)} maxLength={32} />
      </label>
      <div>
        <Button onClick={run} disabled={busy}>
          {busy ? <Loader2 className="animate-spin" /> : <Share2 />} {t('Exportar')}
        </Button>
      </div>
    </Card>
  )
}

function General({ server, onChanged }: { server: ServerInfo; onChanged: () => void }) {
  const [name, setName] = useState(server.name)
  const showError = useLauncher((s) => s.showError)
  const actions = useInstanceActions()
  const locked = useLauncher((s) => anyBusy(s))
  const valid = name.trim().length >= 1 && name.trim().length <= 40

  const save = async () => {
    try {
      await backend().updateInstance(server.id, { name: name.trim() })
      onChanged()
      toast.success(t('Nome salvo'))
    } catch (err) {
      showError(err)
    }
  }
  const pick = async () => {
    try {
      const img = await backend().pickImage()
      if (!img) return
      await backend().setInstanceIcon(server.id, img.path)
      onChanged()
    } catch (err) {
      showError(err)
    }
  }
  const clear = async () => {
    await backend().clearInstanceIcon(server.id)
    onChanged()
  }
  return (
    <Card className="flex flex-col gap-4 p-4">
      <h3 className="text-sm font-semibold">{t('Geral')}</h3>
      <div className="flex items-start gap-4">
        <ImagePick url={server.icon} onPick={pick} onClear={server.icon ? clear : undefined} />
        <div className="flex min-w-0 flex-1 flex-col gap-1.5 text-sm">
          <label htmlFor="inst-nome">{t('Nome')}</label>
          <div className="flex gap-2">
            <Input id="inst-nome" value={name} onChange={(e) => setName(e.target.value)} maxLength={40} aria-invalid={!valid} />
            <Button variant="secondary" onClick={save} disabled={!valid || name.trim() === server.name}>
              {t('Salvar')}
            </Button>
          </div>
          <span className="text-xs text-muted-foreground">{t('Clique na imagem para trocar. PNG, JPG, WEBP ou GIF até 5 MB.')}</span>
        </div>
      </div>
      <div className="flex flex-wrap gap-2 border-t border-border pt-3">
        <Tooltip content={t('Confere e baixa de novo os arquivos do Minecraft, do loader e das bibliotecas. Mundos, mods e configs não mudam.')}>
          <Button variant="secondary" onClick={() => void actions.repair(server.id)} disabled={locked}>
            <Wrench /> {t('Reparar')}
          </Button>
        </Tooltip>
        <Button variant="secondary" onClick={() => void actions.duplicate(server.id)} disabled={locked}>
          <Copy /> {t('Duplicar')}
        </Button>
        <Button variant="destructive" onClick={() => void actions.remove(server.id, server.name)} disabled={locked}>
          <Trash2 /> {t('Excluir')}
        </Button>
      </div>
    </Card>
  )
}

function VersionCard({ server, onChanged }: { server: ServerInfo; onChanged: () => void }) {
  const s = backend().instanceSettings(server.id)
  const showError = useLauncher((st) => st.showError)
  const locked = useLauncher((st) => anyBusy(st))
  const [loader, setLoader] = useState<LoaderId>(s.loader)
  const [mc, setMc] = useState(s.mcVersion)
  const [lv, setLv] = useState(s.loaderVersion ?? '')
  const [snapshots, setSnapshots] = useState(false)
  const all = useAsync(() => backend().gameVersions(), [])
  const supported = useAsync(() => backend().supportedVersions(loader), [loader])
  const versions = useMemo(() => {
    const list = (all.data ?? []).filter((v) => snapshots || v.type === 'release' || v.id === s.mcVersion)
    const ok = supported.data
    return ok ? list.filter((v) => ok.includes(v.id)) : list
  }, [all.data, supported.data, snapshots, s.mcVersion])
  const loaderVersions = useAsync(() => (loader === 'vanilla' || !mc ? Promise.resolve([]) : backend().loaderVersions(loader, mc)), [loader, mc])
  useEffect(() => {
    if (versions.length && !versions.some((v) => v.id === mc)) setMc(versions[0].id)
  }, [versions, mc])
  useEffect(() => {
    const list = loaderVersions.data ?? []
    if (list.length && !list.some((l) => l.id === lv)) setLv((list.find((l) => l.stable) ?? list[0]).id)
  }, [loaderVersions.data, lv])
  const changed = loader !== s.loader || mc !== s.mcVersion || (loader !== 'vanilla' && lv !== (s.loaderVersion ?? ''))
  const save = async () => {
    try {
      await backend().updateInstance(server.id, { loader, mcVersion: mc, loaderVersion: loader === 'vanilla' ? null : lv })
      onChanged()
      toast.success(t('Versão trocada'), { description: t('Mods sem versão para {mc} podem não abrir. Confira em Conteúdo.', { mc }) })
    } catch (err) {
      showError(err)
    }
  }
  return (
    <Card className="flex flex-col gap-4 p-4">
      <h3 className="text-sm font-semibold">{t('Versão')}</h3>
      <Tabs value={loader} onValueChange={(v) => setLoader(v as LoaderId)} variant="pill">
        <TabsList aria-label={t('Loader')}>
          {loaders.map((l) => (
            <TabsTrigger key={l.id} value={l.id}>
              {l.label}
            </TabsTrigger>
          ))}
        </TabsList>
      </Tabs>
      <div className="grid gap-3 sm:grid-cols-2">
        <label className="flex flex-col gap-1.5 text-sm">
          {t('Versão do Minecraft')}
          <Select aria-label={t('Versão do Minecraft')} value={mc} onValueChange={setMc} className="w-full" options={versions.map((v) => ({ value: v.id, label: v.id, hint: v.type === 'release' ? undefined : 'snapshot' }))} />
        </label>
        {loader !== 'vanilla' && (
          <label className="flex flex-col gap-1.5 text-sm">
            {t('Versão do loader')}
            <Select aria-label={t('Versão do loader')} value={lv} onValueChange={setLv} className="w-full" options={(loaderVersions.data ?? []).map((l) => ({ value: l.id, label: l.id, hint: l.stable ? t('estável') : undefined }))} />
          </label>
        )}
      </div>
      <label className="flex items-center gap-2 text-sm text-muted-foreground">
        <Checkbox checked={snapshots} onCheckedChange={(v) => setSnapshots(v === true)} />
        {t('Mostrar snapshots')}
      </label>
      <div>
        <Button onClick={save} disabled={!changed || locked || (loader !== 'vanilla' && !lv)}>
          {t('Trocar versão')}
        </Button>
      </div>
    </Card>
  )
}

/** Aviso de versão nova, lista de versões, voltar e a troca que ficou pela metade (só modpacks com origem no Modrinth/CurseForge). */
function PackVersions({ server, onChanged }: { server: ServerInfo; onChanged: () => void }) {
  const [rev, setRev] = useState(0)
  const info = useAsync(() => backend().instanceVersions(server.id), [server.id, rev])
  const missing = useAsync(() => backend().modpackMissing(server.id), [server.id, rev])
  const [open, setOpen] = useState(false)
  const [busy, setBusy] = useState(false)
  const confirm = useLauncher((s) => s.confirm)
  const switchModpack = useLauncher((s) => s.switchModpack)
  const openMissing = useLauncher((s) => s.openMissing)
  const showError = useLauncher((s) => s.showError)
  // A troca em andamento (desta página ou de antes de sair dela) e a tarefa com o progresso.
  const running = useLauncher((s) => (s.packSwitch?.id === server.id ? s.packSwitch : null))
  const task = useLauncher((s) => s.tasks.find((x) => x.id === running?.taskId))
  const setPackUpdate = useLauncher((s) => s.setPackUpdate)
  const locked = useLauncher((s) => anyBusy(s)) || busy || running != null
  // A tela dos que faltam fechou (arquivos chegaram, cancelou ou só fechou): recarrega a faixa e o conteúdo.
  const closed = useLauncher((s) => s.missingClosed)
  const seenClosed = useRef(closed)
  useEffect(() => {
    if (seenClosed.current === closed) return
    seenClosed.current = closed
    setRev((r) => r + 1)
    onChanged()
  }, [closed, onChanged])
  const v = info.data
  // A barra lateral mostra o mesmo aviso de versão nova que esta página.
  useEffect(() => {
    if (v) setPackUpdate(server.id, v.update && !v.switching ? v.update.name : null)
  }, [v, server.id, setPackUpdate])
  if (!v) return null
  const files = missing.data ?? []
  const refresh = () => {
    setRev((r) => r + 1)
    onChanged()
  }

  const change = async (to: PackVersion, title: string) => {
    const ok = await confirm({ title, body: t('Os arquivos do pack são trocados; seus mundos e mods ficam. Um backup é feito antes.'), confirm: t('Trocar') })
    if (!ok) return
    setOpen(false)
    setBusy(true)
    await switchModpack(server.id, server.name, to.id, to.name)
    setBusy(false)
    refresh()
  }
  const revert = async () => {
    const ok = await confirm({ title: t('Voltar para {version}?', { version: v.backup! }), body: t('O que mudou desde a troca, inclusive o progresso nos mundos, vai para a lixeira do sistema.'), confirm: t('Voltar'), tone: 'danger' })
    if (!ok) return
    setBusy(true)
    try {
      // Troca esperando arquivos: voltar é cancelar a troca (restaura o backup dela).
      await (v.switching ? backend().cancelModpack(server.id) : backend().revertModpack(server.id))
      toast.success(t('Versão trocada'))
    } catch (err) {
      showError(err)
    } finally {
      setBusy(false)
      refresh()
    }
  }
  const cancelSwitch = async () => {
    setBusy(true)
    try {
      await backend().cancelModpack(server.id)
    } catch (err) {
      showError(err)
    } finally {
      setBusy(false)
      refresh()
    }
  }

  const bar = 'flex flex-wrap items-center gap-3 rounded-lg border border-border bg-card px-4 py-2.5 text-sm'
  return (
    <>
      {running && (
        <div className={`${bar} border-primary/60 bg-primary-soft/40`} role="status">
          <Loader2 className="size-4 shrink-0 animate-spin text-primary" aria-hidden />
          <span className="flex min-w-0 flex-1 flex-col gap-1.5">
            <span className="font-medium">{running.to ? t('Atualizando para {version}…', { version: running.to }) : t('Trocando de versão…')}</span>
            <span className="truncate text-xs text-muted-foreground">{task?.detail}</span>
            <Progress value={task?.progress ?? 0} label={t('Progresso da atualização')} />
          </span>
          {task?.progress != null && <span className="font-mono text-xs text-muted-foreground">{Math.round(task.progress)}%</span>}
        </div>
      )}
      {files.length > 0 && (
        <div className={bar}>
          <span className="flex-1">{t('Faltam {n} arquivos', { n: files.length })}</span>
          <Button variant="secondary" size="sm" disabled={locked} onClick={() => openMissing({ id: server.id, title: server.name, files, switch: v.switching })}>
            {t('Ver arquivos')}
          </Button>
          {v.switching && v.backup && (
            <Button variant="secondary" size="sm" onClick={revert} disabled={locked}>
              {t('Voltar à versão {version}', { version: v.backup })}
            </Button>
          )}
        </div>
      )}
      {files.length === 0 && v.switching && (
        <div className={bar}>
          <span className="flex-1">{t('A troca de versão não terminou.')}</span>
          <Button variant="secondary" size="sm" onClick={cancelSwitch} disabled={locked}>
            {t('Cancelar troca')}
          </Button>
        </div>
      )}
      {!running && !v.switching && v.update && (
        <div className={`${bar} border-primary/60`}>
          <ArrowUp className="size-4 shrink-0 text-primary" aria-hidden />
          <span className="flex-1">{t('Versão nova disponível: {version}', { version: v.update.name })}</span>
          <Button size="sm" onClick={() => void change(v.update!, t('Atualizar para {version}?', { version: v.update!.name }))} disabled={locked}>
            {t('Atualizar')}
          </Button>
        </div>
      )}
      {(v.backup || (!v.switching && v.versions.length > 0)) && (
        <div className="flex flex-wrap gap-2">
          {!v.switching && v.versions.length > 0 && (
            <Button variant="secondary" size="sm" onClick={() => setOpen(true)} disabled={locked}>
              {t('Versões')}
            </Button>
          )}
          {v.backup && !v.switching && (
            <Button variant="secondary" size="sm" onClick={revert} disabled={locked}>
              {t('Voltar à versão {version}', { version: v.backup! })}
            </Button>
          )}
        </div>
      )}
      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent title={t('Versões')}>
          <ul className="flex max-h-[50vh] flex-col overflow-y-auto">
            {v.versions.map((x) => {
              const current = x.id === v.installed
              return (
                <li key={x.id} className="flex items-center gap-3 border-t border-border py-2 first:border-t-0">
                  <span className="flex min-w-0 flex-1 flex-col">
                    <span className="flex items-center gap-1.5 truncate text-sm font-medium">
                      {x.name}
                      {current && <Badge tone="primary">{t('instalada')}</Badge>}
                      {!x.release && <Badge>{t('beta')}</Badge>}
                    </span>
                    <span className="truncate font-mono text-2xs text-muted-2">{[x.mcVersion, x.loader, x.date ? formatDate(x.date) : ''].filter(Boolean).join(' · ')}</span>
                  </span>
                  {!current && (
                    <Button variant="secondary" size="sm" disabled={locked} onClick={() => void change(x, t('Trocar para {version}?', { version: x.name }))}>
                      {t('Trocar')}
                    </Button>
                  )}
                </li>
              )
            })}
          </ul>
        </DialogContent>
      </Dialog>
    </>
  )
}

function JavaMemory({ server, onChanged }: { server: ServerInfo; onChanged: () => void }) {
  const s = backend().instanceSettings(server.id)
  const g = backend().gameSettings()
  const showError = useLauncher((st) => st.showError)
  const memory = useMemoryField(s.ramMb)
  const [jvm, setJvm] = useState(s.jvmArgs)
  const [java, setJava] = useState(s.javaPath ?? '')
  const [customWindow, setCustomWindow] = useState(s.width != null)
  const [width, setWidth] = useState(String(s.width ?? g.width))
  const [height, setHeight] = useState(String(s.height ?? g.height))
  const [fullscreen, setFullscreen] = useState(s.fullscreen)

  const save = async () => {
    try {
      await backend().updateInstance(server.id, {
        ramMb: memory.ramMb,
        jvmArgs: jvm,
        javaPath: java.trim() || null,
        width: customWindow ? Number(width) || null : null,
        height: customWindow ? Number(height) || null : null,
        fullscreen,
      })
      onChanged()
      toast.success(t('Configurações salvas'))
    } catch (err) {
      showError(err)
    }
  }

  return (
    <Card className="flex flex-col gap-4 p-4">
      <div className="flex flex-col gap-1">
        <h3 className="text-sm font-semibold">{t('Java e memória')}</h3>
        <p className="text-xs text-muted-foreground">{t('No seu modpack tudo é livre. O launcher baixa sozinho o Java certo para a versão do Minecraft.')}</p>
      </div>
      <PresetPicker
        value={s.preset ?? 'custom'}
        suggested={g.suggestedPreset}
        systemGb={g.systemRamGB}
        onPick={async (id) => {
          try {
            await backend().updateInstance(server.id, { preset: id })
            onChanged()
            toast.success(t('Predefinição aplicada'))
          } catch (err) {
            showError(err)
          }
        }}
      />
      {memory.field}
      <label className="flex flex-col gap-1.5 text-sm">
        {t('Argumentos da JVM')}
        <Input value={jvm} onChange={(e) => setJvm(e.target.value)} placeholder="-XX:+UseG1GC" className="font-mono" />
      </label>
      <label className="flex flex-col gap-1.5 text-sm">
        {t('Caminho do Java')}
        <Input value={java} onChange={(e) => setJava(e.target.value)} placeholder={t('Automático')} className="font-mono" />
      </label>
      <div className="flex flex-col gap-2 border-t border-border pt-3">
        <label className="flex items-center gap-2 text-sm">
          <Checkbox checked={customWindow} onCheckedChange={(v) => setCustomWindow(v === true)} />
          {t('Tamanho de janela próprio')}
        </label>
        {customWindow && (
          <div className="flex items-center gap-2">
            <Input value={width} onChange={(e) => setWidth(e.target.value.replace(/\D/g, ''))} className="w-24 font-mono" aria-label={t('Largura')} />
            <span className="text-muted-2">×</span>
            <Input value={height} onChange={(e) => setHeight(e.target.value.replace(/\D/g, ''))} className="w-24 font-mono" aria-label={t('Altura')} />
          </div>
        )}
        <label className="flex items-center gap-2 text-sm">
          <Switch checked={fullscreen} onCheckedChange={setFullscreen} />
          {t('Tela cheia')}
        </label>
      </div>
      <div>
        <Button onClick={save}>{t('Salvar')}</Button>
      </div>
    </Card>
  )
}

export function InstancePage({ server }: { server: ServerInfo }) {
  const [params, setParams] = useSearchParams()
  const [kind, setKind] = useState<ContentType>((params.get('tipo') as ContentType) ?? 'mod')
  const refreshServers = useLauncher((s) => s.refreshServers)
  const refreshInstances = useLauncher((s) => s.refreshInstances)
  const [rev, setRev] = useState(0)
  const aba = params.get('aba')
  const tab = aba == null || aba === 'mods' ? 'conteudo' : aba
  const s = backend().instanceSettings(server.id)
  const loaderless = s.loader === 'vanilla'
  const changed = () => {
    refreshServers()
    setRev((r) => r + 1)
  }
  useEffect(() => {
    void refreshInstances()
  }, [refreshInstances])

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
      </div>
      <div className="mx-auto -mt-14 flex w-full max-w-[1400px] flex-col gap-5 px-6 pb-6">
        <header className="relative flex flex-wrap items-end gap-4">
          <ServerIcon server={server} className="size-24 rounded-lg border-2 border-primary-line bg-card text-3xl" />
          <div className="flex min-w-0 flex-1 flex-col gap-2">
            <h1 className="text-2xl font-bold">{server.name}</h1>
            <div className="flex flex-wrap gap-1.5">
              <Badge>{server.loader}</Badge>
              <Badge>Minecraft {server.mcVersion}</Badge>
              {s.loaderVersion && <Badge tone="primary">{server.loader} {s.loaderVersion}</Badge>}
            </div>
            <p className="font-mono text-2xs text-muted-2">
              {[playTimeLabel(s.playTimeMs), lastPlayedLabel(s.lastPlayed, new Date())].filter(Boolean).join(' · ')}
            </p>
          </div>
          <div className="flex flex-wrap gap-2">
            <Tooltip content={t('Abrir pasta do modpack')} side="top">
              <Button variant="secondary" size="icon" className="size-12" aria-label={t('Abrir pasta do modpack')} onClick={() => backend().openGameFolder(server.id, PROFILE_ID)}>
                <FolderOpen />
              </Button>
            </Tooltip>
            <PlayButton />
          </div>
        </header>

        <PackVersions server={server} onChanged={changed} />

        <Tabs value={tab} onValueChange={(v) => setParams({ aba: v }, { replace: true })}>
          <TabsList aria-label={t('Seções do modpack')}>
            <TabsTrigger value="conteudo">{t('Conteúdo')}</TabsTrigger>
            <TabsTrigger value="mundos">{t('Mundos')}</TabsTrigger>
            <TabsTrigger value="arquivos">{t('Arquivos')}</TabsTrigger>
            <TabsTrigger value="capturas">{t('Capturas')}</TabsTrigger>
            <TabsTrigger value="logs">{t('Logs')}</TabsTrigger>
            <TabsTrigger value="compartilhar">{t('Compartilhar')}</TabsTrigger>
            <TabsTrigger value="config">{t('Configurações')}</TabsTrigger>
          </TabsList>
          <TabsContent value="conteudo" className="flex flex-col gap-3 pt-4">
            <Tabs value={kind} onValueChange={(v) => setKind(v as ContentType)} variant="pill">
              <TabsList aria-label={t('Tipo de conteúdo')}>
                {kinds.map((k) => (
                  <TabsTrigger key={k.id} value={k.id}>
                    {t(k.label)}
                  </TabsTrigger>
                ))}
              </TabsList>
            </Tabs>
            <ContentTable key={`${server.id}-${kind}-${rev}`} serverId={server.id} profileId={PROFILE_ID} type={kind} loaderless={loaderless} instance />
          </TabsContent>
          <TabsContent value="mundos" className="pt-4">
            <Worlds id={server.id} />
          </TabsContent>
          <TabsContent value="arquivos" className="pt-4">
            <Files id={server.id} />
          </TabsContent>
          <TabsContent value="capturas" className="pt-4">
            <Screenshots serverId={server.id} profileId={PROFILE_ID} />
          </TabsContent>
          <TabsContent value="logs" className="pt-4">
            <Logs serverId={server.id} profileId={PROFILE_ID} />
          </TabsContent>
          <TabsContent value="compartilhar" className="pt-4">
            <Share server={server} />
          </TabsContent>
          <TabsContent value="config" className="pt-4">
            <div className={cn('grid items-start gap-3 lg:grid-cols-2')} key={rev}>
              <div className="flex flex-col gap-3">
                <General server={server} onChanged={changed} />
                <VersionCard server={server} onChanged={changed} />
              </div>
              <JavaMemory server={server} onChanged={changed} />
            </div>
          </TabsContent>
        </Tabs>
      </div>
    </div>
  )
}
