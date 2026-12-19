import { Copy, FolderOpen, MoreHorizontal, Pencil, Play, SlidersHorizontal, Trash2, Wrench } from 'lucide-react'
import { useState, type ReactNode } from 'react'
import { useNavigate } from 'react-router'
import { toast } from 'sonner'
import { backend, type PerformancePreset, type ServerInfo } from '@/backend'
import { useInstanceActions } from '@/components/shared/instance-actions'
import { useMemoryField } from '@/components/shared/memory-field'
import { PresetPicker } from '@/components/shared/preset-picker'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent } from '@/components/ui/dialog'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { Switch } from '@/components/ui/switch'
import { t } from '@/i18n'
import { cn } from '@/lib/utils'
import { anyBusy, canSwitch, runOf, useLauncher } from '@/store/launcher'

/** Memória própria e tela cheia de um modpack, sem abrir a página dele. */
function QuickSettings({ server, onClose }: { server: ServerInfo; onClose: () => void }) {
  const s = backend().instanceSettings(server.id)
  const showError = useLauncher((st) => st.showError)
  const refreshServers = useLauncher((st) => st.refreshServers)
  const memory = useMemoryField(s.ramMb)
  const [fullscreen, setFullscreen] = useState(s.fullscreen)

  const save = async () => {
    try {
      await backend().updateInstance(server.id, { ramMb: memory.ramMb, fullscreen })
      refreshServers()
      toast.success(t('Configurações salvas'))
      onClose()
    } catch (err) {
      showError(err)
    }
  }

  const g = backend().gameSettings()
  const pick = async (id: PerformancePreset) => {
    try {
      await backend().updateInstance(server.id, { preset: id })
      refreshServers()
      toast.success(t('Predefinição aplicada'))
      onClose()
    } catch (err) {
      showError(err)
    }
  }

  return (
    <div className="flex flex-col gap-4">
      <PresetPicker value={s.preset ?? 'custom'} suggested={g.suggestedPreset} systemGb={g.systemRamGB} onPick={(id) => void pick(id)} />
      {memory.field}
      <label className="flex items-center justify-between gap-2 text-sm">
        {t('Tela cheia')}
        <Switch checked={fullscreen} onCheckedChange={setFullscreen} />
      </label>
      <div className="flex justify-end">
        <Button onClick={() => void save()}>{t('Salvar')}</Button>
      </div>
    </div>
  )
}

/**
 * O menu de três pontinhos de um item da barra lateral. O botão aparece ao passar o mouse e no foco; o clique direito
 * abre o mesmo menu (é o caminho com a barra recolhida). Servidor oficial: só Jogar, Reparar e Abrir pasta.
 */
export function SidebarItemMenu({ server, collapsed, children }: { server: ServerInfo; collapsed: boolean; children: ReactNode }) {
  const [open, setOpen] = useState(false)
  const [quick, setQuick] = useState(false)
  // Mudar conteúdo segue travado com qualquer jogo aberto; jogar outro modpack depende da opção de vários jogos.
  const locked = useLauncher((s) => anyBusy(s))
  const playLocked = useLauncher((s) => !canSwitch(s) || runOf(s, server.id) !== 'idle')
  const selectServer = useLauncher((s) => s.selectServer)
  const launchGame = useLauncher((s) => s.launchGame)
  const navigate = useNavigate()
  const actions = useInstanceActions()
  const instance = server.kind === 'instance'

  const play = () => {
    selectServer(server.id)
    void launchGame()
  }

  return (
    <div
      className="group relative"
      onContextMenu={(e) => {
        // Eventos do React atravessam portais: um clique direito no diálogo ou no próprio menu não reabre o menu.
        if (!e.currentTarget.contains(e.target as Node)) return
        e.preventDefault()
        setOpen(true)
      }}
    >
      {children}
      <DropdownMenu open={open} onOpenChange={setOpen}>
        <DropdownMenuTrigger asChild>
          <button
            type="button"
            tabIndex={collapsed ? -1 : undefined}
            aria-label={t('Opções de {name}', { name: server.name })}
            className={cn(
              'absolute right-1 top-1/2 grid size-6 -translate-y-1/2 cursor-pointer place-items-center rounded-sm text-muted-foreground opacity-0 transition-opacity hover:bg-border-2 hover:text-foreground focus-visible:opacity-100 group-focus-within:opacity-100 group-hover:opacity-100 data-[state=open]:opacity-100',
              collapsed && 'pointer-events-none size-0 overflow-hidden',
            )}
          >
            <MoreHorizontal className="size-4" />
          </button>
        </DropdownMenuTrigger>
        <DropdownMenuContent side="right" align="start">
          <DropdownMenuItem disabled={playLocked} onSelect={play}>
            <Play /> {t('Jogar')}
          </DropdownMenuItem>
          {instance && (
            <>
              <DropdownMenuItem
                disabled={locked}
                onSelect={() => {
                  selectServer(server.id)
                  navigate('/perfil?aba=config')
                }}
              >
                <Pencil /> {t('Editar')}
              </DropdownMenuItem>
              <DropdownMenuItem disabled={locked} onSelect={() => setQuick(true)}>
                <SlidersHorizontal /> {t('Configurações rápidas')}
              </DropdownMenuItem>
            </>
          )}
          <DropdownMenuItem onSelect={() => backend().openGameFolder(server.id, backend().selectedProfileId(server.id))}>
            <FolderOpen /> {t('Abrir pasta')}
          </DropdownMenuItem>
          <DropdownMenuSeparator />
          <DropdownMenuItem disabled={locked} onSelect={() => void actions.repair(server.id)}>
            <Wrench /> {t('Reparar')}
          </DropdownMenuItem>
          {instance && (
            <>
              <DropdownMenuItem disabled={locked} onSelect={() => void actions.duplicate(server.id)}>
                <Copy /> {t('Duplicar')}
              </DropdownMenuItem>
              <DropdownMenuSeparator />
              <DropdownMenuItem tone="danger" disabled={locked} onSelect={() => void actions.remove(server.id, server.name)}>
                <Trash2 /> {t('Excluir')}
              </DropdownMenuItem>
            </>
          )}
        </DropdownMenuContent>
      </DropdownMenu>
      {instance && (
        <Dialog open={quick} onOpenChange={setQuick}>
          <DialogContent title={t('Configurações rápidas')} description={server.name}>
            {quick && <QuickSettings server={server} onClose={() => setQuick(false)} />}
          </DialogContent>
        </Dialog>
      )}
    </div>
  )
}
