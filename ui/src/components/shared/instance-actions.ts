import { useLocation, useNavigate } from 'react-router'
import { toast } from 'sonner'
import { backend } from '@/backend'
import { t } from '@/i18n'
import { useLauncher } from '@/store/launcher'

/** Duplicar, excluir e reparar um modpack: a página do modpack e o menu da barra lateral usam os mesmos. */
export function useInstanceActions() {
  const refreshServers = useLauncher((s) => s.refreshServers)
  const selectServer = useLauncher((s) => s.selectServer)
  const showError = useLauncher((s) => s.showError)
  const confirm = useLauncher((s) => s.confirm)
  const verifyFiles = useLauncher((s) => s.verifyFiles)
  const navigate = useNavigate()
  const { pathname } = useLocation()

  const duplicate = async (id: string) => {
    try {
      const copy = await backend().duplicateInstance(id)
      refreshServers()
      selectServer(copy)
      toast.success(t('Modpack duplicado'))
    } catch (err) {
      showError(err)
    }
  }

  const remove = async (id: string, name: string) => {
    const ok = await confirm({
      title: t('Excluir o modpack {name}?', { name }),
      body: t('A pasta do modpack (mundos, mods, capturas e configs) vai para a lixeira do sistema.'),
      confirm: t('Excluir'),
      tone: 'danger',
    })
    if (!ok) return
    // Só sai da tela se ela for a do modpack excluído.
    const wasOpen = useLauncher.getState().serverId === id && pathname.startsWith('/perfil')
    try {
      await backend().removeInstance(id)
      refreshServers()
      if (wasOpen) navigate('/')
      toast(t('{name} excluído', { name }))
    } catch (err) {
      showError(err)
    }
  }

  /** O Verificar do servidor ou modpack `id` (no modpack do jogador ele refaz Mojang, loader e bibliotecas). */
  const repair = async (id: string) => {
    selectServer(id)
    await verifyFiles()
  }

  return { duplicate, remove, repair }
}
