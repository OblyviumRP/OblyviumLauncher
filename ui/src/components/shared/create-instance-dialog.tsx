import { FileUp, ImagePlus, Loader2, X } from 'lucide-react'
import { Dialog as DialogPrimitive } from 'radix-ui'
import { useEffect, useMemo, useState } from 'react'
import { useNavigate } from 'react-router'
import { backend, type LoaderId } from '@/backend'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { DialogContent } from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { Select } from '@/components/ui/select'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { t } from '@/i18n'
import { useAsync } from '@/lib/use-async'
import { useLauncher } from '@/store/launcher'

const loaders: { id: LoaderId; label: string }[] = [
  { id: 'vanilla', label: 'Vanilla' },
  { id: 'fabric', label: 'Fabric' },
  { id: 'forge', label: 'Forge' },
  { id: 'neoforge', label: 'NeoForge' },
]

export function ImagePick({ url, onPick, onClear, size = 'size-20' }: { url: string | null; onPick: () => void; onClear?: () => void; size?: string }) {
  return (
    <div className="relative shrink-0">
      <button
        type="button"
        onClick={onPick}
        aria-label={t('Escolher imagem')}
        className={`group grid ${size} cursor-pointer place-items-center overflow-hidden rounded-lg border-2 border-dashed border-border-2 bg-surface-2 text-muted-foreground transition-colors hover:border-primary hover:text-primary-light`}
      >
        {url ? <img src={url} alt="" className="size-full object-cover" /> : <ImagePlus className="size-6" />}
      </button>
      {url && onClear && (
        <button type="button" onClick={onClear} aria-label={t('Remover imagem')} className="absolute -right-1.5 -top-1.5 grid size-5 cursor-pointer place-items-center rounded-full border border-border-2 bg-card text-muted-foreground hover:text-foreground">
          <X className="size-3" />
        </button>
      )}
    </div>
  )
}

function Form({ onDone }: { onDone: () => void }) {
  const navigate = useNavigate()
  const showError = useLauncher((s) => s.showError)
  const refreshServers = useLauncher((s) => s.refreshServers)
  const selectServer = useLauncher((s) => s.selectServer)
  const importMrpack = useLauncher((s) => s.importMrpack)
  const [name, setName] = useState('')
  const [image, setImage] = useState<{ path: string; url: string } | null>(null)
  const [loader, setLoader] = useState<LoaderId>('fabric')
  const [snapshots, setSnapshots] = useState(false)
  const [mc, setMc] = useState('')
  const [lv, setLv] = useState('')
  const [saving, setSaving] = useState(false)
  // O importar baixa o modpack inteiro antes de abrir: o botão mostra o andamento da tarefa.
  const [importing, setImporting] = useState(false)
  const [importTask, setImportTask] = useState<string | null>(null)
  const task = useLauncher((s) => (importTask ? s.tasks.find((x) => x.id === importTask) : undefined))

  const all = useAsync(() => backend().gameVersions(), [])
  const supported = useAsync(() => backend().supportedVersions(loader), [loader])
  const versions = useMemo(() => {
    const list = (all.data ?? []).filter((v) => (snapshots ? true : v.type === 'release'))
    const ok = supported.data
    return ok ? list.filter((v) => ok.includes(v.id)) : list
  }, [all.data, supported.data, snapshots])
  const loaderVersions = useAsync(() => (loader === 'vanilla' || !mc ? Promise.resolve([]) : backend().loaderVersions(loader, mc)), [loader, mc])

  useEffect(() => {
    if (versions.length && !versions.some((v) => v.id === mc)) setMc(versions[0].id)
  }, [versions, mc])
  useEffect(() => {
    const list = loaderVersions.data ?? []
    if (!list.some((l) => l.id === lv)) setLv((list.find((l) => l.stable) ?? list[0])?.id ?? '')
  }, [loaderVersions.data, lv])

  const nameError = name.trim().length > 40 ? t('Use até 40 caracteres.') : null
  const ready = name.trim() && !nameError && mc && (loader === 'vanilla' || lv) && !saving && !importing

  const pick = async () => {
    try {
      const img = await backend().pickImage()
      if (img) setImage(img)
    } catch (err) {
      showError(err)
    }
  }

  const open = (id: string) => {
    refreshServers()
    selectServer(id)
    onDone()
    navigate('/perfil')
  }

  const submit = async (e: React.FormEvent) => {
    e.preventDefault()
    if (!ready) return
    setSaving(true)
    try {
      const id = await backend().createInstance({ name: name.trim(), mcVersion: mc, loader, loaderVersion: loader === 'vanilla' ? null : lv, iconPath: image?.path ?? null })
      open(id)
    } catch (err) {
      showError(err, 'Não foi possível criar o modpack')
    } finally {
      setSaving(false)
    }
  }

  const doImport = async () => {
    setImporting(true)
    try {
      const id = await importMrpack(undefined, setImportTask)
      if (id) open(id)
    } finally {
      setImporting(false)
      setImportTask(null)
    }
  }

  return (
    <form onSubmit={submit} className="flex flex-col gap-4">
      <div className="flex items-start gap-4">
        <ImagePick url={image?.url ?? null} onPick={pick} onClear={() => setImage(null)} />
        <label className="flex min-w-0 flex-1 flex-col gap-1.5 text-sm">
          {t('Nome')}
          <Input value={name} onChange={(e) => setName(e.target.value)} maxLength={40} autoFocus placeholder={t('Meu modpack')} aria-invalid={!!nameError} />
          {nameError && <span className="text-xs text-danger-fg">{nameError}</span>}
          <span className="text-xs text-muted-foreground">{t('Clique no quadrado para pôr uma imagem sua.')}</span>
        </label>
      </div>
      <div className="flex flex-col gap-1.5 text-sm">
        {t('Loader')}
        <Tabs value={loader} onValueChange={(v) => setLoader(v as LoaderId)} variant="pill">
          <TabsList aria-label={t('Loader')}>
            {loaders.map((l) => (
              <TabsTrigger key={l.id} value={l.id}>
                {l.label}
              </TabsTrigger>
            ))}
          </TabsList>
        </Tabs>
      </div>
      <div className="grid gap-3 sm:grid-cols-2">
        <label className="flex flex-col gap-1.5 text-sm">
          {t('Versão do Minecraft')}
          {all.loading || supported.loading ? (
            <span className="flex h-8 items-center gap-2 text-xs text-muted-foreground">
              <Loader2 className="size-3.5 animate-spin" /> {t('Carregando…')}
            </span>
          ) : (
            <Select aria-label={t('Versão do Minecraft')} value={mc} onValueChange={setMc} className="w-full" options={versions.map((v) => ({ value: v.id, label: v.id, hint: v.type === 'release' ? undefined : 'snapshot' }))} />
          )}
        </label>
        {loader !== 'vanilla' && (
          <label className="flex flex-col gap-1.5 text-sm">
            {t('Versão do {loader}', { loader: loaders.find((l) => l.id === loader)!.label })}
            {loaderVersions.loading ? (
              <span className="flex h-8 items-center gap-2 text-xs text-muted-foreground">
                <Loader2 className="size-3.5 animate-spin" /> {t('Carregando…')}
              </span>
            ) : (
              <Select aria-label={t('Versão do loader')} value={lv} onValueChange={setLv} className="w-full" options={(loaderVersions.data ?? []).map((l) => ({ value: l.id, label: l.id, hint: l.stable ? t('estável') : undefined }))} />
            )}
          </label>
        )}
      </div>
      <label className="flex items-center gap-2 text-sm text-muted-foreground">
        <Checkbox checked={snapshots} onCheckedChange={(v) => setSnapshots(v === true)} />
        {t('Mostrar snapshots')}
      </label>
      {!!(all.error || supported.error) && <p className="text-xs text-danger-fg">{t('Não foi possível carregar as versões. Verifique a conexão.')}</p>}
      <p className="rounded-md border border-border bg-surface-2 px-3 py-2 text-xs text-muted-foreground">{t('Modpacks criados por você entram em qualquer servidor, menos no Oblyvium. Para o Oblyvium, use os modpacks oficiais.')}</p>
      <div className="flex flex-wrap items-center gap-2">
        <Button type="button" variant="secondary" onClick={doImport} disabled={saving || importing}>
          {importing ? <Loader2 className="animate-spin" /> : <FileUp />}{' '}
          {importing ? (task ? `${task.detail}${task.progress != null ? ` · ${Math.round(task.progress)}%` : ''}` : t('Preparando…')) : t('Importar .mrpack')}
        </Button>
        <div className="flex-1" />
        <Button type="button" variant="secondary" onClick={onDone} disabled={saving || importing}>
          {t('Cancelar')}
        </Button>
        <Button type="submit" disabled={!ready}>
          {saving && <Loader2 className="animate-spin" />} {t('Criar')}
        </Button>
      </div>
    </form>
  )
}

export function CreateInstanceDialog({ open, onOpenChange }: { open: boolean; onOpenChange: (v: boolean) => void }) {
  return (
    <DialogPrimitive.Root open={open} onOpenChange={onOpenChange}>
      {open && (
        <DialogContent title={t('Criar modpack')} description={t('Escolha a versão e o loader. Depois é só adicionar mods, resource packs e shaders.')}>
          <Form onDone={() => onOpenChange(false)} />
        </DialogContent>
      )}
    </DialogPrimitive.Root>
  )
}
