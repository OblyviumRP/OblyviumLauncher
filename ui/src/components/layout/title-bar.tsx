import { Square } from 'lucide-react'
import { Link } from 'react-router'
import { backend } from '@/backend'
import { t } from '@/i18n'
import { useLauncher } from '@/store/launcher'
import { NotificationCenter } from './notification-center'

// Desenhos dos botões da janela no traço fino do Windows (10×10).
function WindowGlyph({ kind }: { kind: 'minimize' | 'maximize' | 'restore' | 'close' }) {
  return (
    <svg viewBox="0 0 10 10" className="size-2.5" fill="none" stroke="currentColor" strokeWidth="1" aria-hidden shapeRendering="crispEdges">
      {kind === 'minimize' && <path d="M0 5.5h10" />}
      {kind === 'maximize' && <rect x="0.5" y="0.5" width="9" height="9" />}
      {kind === 'restore' && (
        <>
          <rect x="0.5" y="2.5" width="7" height="7" />
          <path d="M2.5 2.5V0.5h7v7h-2" />
        </>
      )}
      {kind === 'close' && <path d="M0.5 0.5l9 9M9.5 0.5l-9 9" shapeRendering="geometricPrecision" />}
    </svg>
  )
}

// Barra de título da janela sem moldura do Electron. Arrastar move a janela e o
// duplo clique maximiza, como no Windows.
export function TitleBar() {
  const current = useLauncher((s) => s.launch)
  // A abertura (ou o último jogo aberto); sem ela, um dos jogos que seguem abertos.
  const other = useLauncher((s) => (s.launch.state === 'idle' ? (Object.keys(s.games)[0] ?? null) : null))
  const launch = other ? { ...current, state: 'running' as const, serverId: other } : current
  const server = useLauncher((s) => s.servers.find((x) => x.id === launch.serverId))
  const b = backend()
  const maximized = useLauncher((s) => s.windowMaximized)
  const stop = useLauncher((s) => s.stopGame)
  const confirm = useLauncher((s) => s.confirm)
  const onStop = async () => {
    if (launch.state === 'running') {
      const ok = await confirm({ title: t('Encerrar o jogo?'), body: t('O Minecraft fecha na hora, sem salvar o que estiver aberto. Prefira sair pelo menu do jogo.'), confirm: t('Encerrar'), tone: 'danger' })
      if (!ok) return
    }
    stop(launch.serverId)
  }

  return (
    <header data-tauri-drag-region className="flex h-10 shrink-0 items-center gap-2 border-b border-border bg-sidebar pl-3 [-webkit-app-region:drag]">
      <div className="flex-1" />
      <div className="flex items-center gap-1 [-webkit-app-region:no-drag]">
        {launch.state !== 'idle' && server && (
          <Link
            to="/console"
            className="mr-1 flex h-7 max-w-80 items-center gap-2 rounded-sm border border-border-2 bg-card px-2.5 text-xs text-foreground hover:bg-accent"
          >
            <span
              className={
                launch.state === 'running' ? 'size-2 shrink-0 rounded-full bg-success-fg' : launch.state === 'crashed' ? 'size-2 shrink-0 rounded-full bg-danger-fg' : 'size-2 shrink-0 animate-pulse rounded-full bg-primary'
              }
              aria-hidden
            />
            <span className="truncate">
              {launch.state === 'preparing' && `${server.name} · ${launch.status}${launch.progress != null ? ` ${Math.round(launch.progress)}%` : ''}`}
              {launch.state === 'running' && t('Jogando {name}', { name: server.name })}
              {launch.state === 'crashed' && t('{name} fechou com erro', { name: server.name })}
            </span>
          </Link>
        )}
        {(launch.state === 'preparing' || launch.state === 'running') && server && (
          <button
            type="button"
            onClick={onStop}
            aria-label={launch.state === 'preparing' ? t('Parar a abertura de {name}', { name: server.name }) : t('Encerrar o jogo')}
            title={launch.state === 'preparing' ? t('Parar') : t('Encerrar')}
            className="mr-1 grid size-7 cursor-pointer place-items-center rounded-sm border border-danger-line bg-danger-soft text-danger-fg hover:bg-danger-line/40"
          >
            <Square className="size-3 fill-current" />
          </button>
        )}
        <NotificationCenter />
      </div>
      <div className="flex h-full [-webkit-app-region:no-drag]">
        <button type="button" aria-label={t('Minimizar')} title={t('Minimizar')} onClick={() => b.windowMinimize()} className="grid h-full w-12 cursor-pointer place-items-center text-muted-foreground hover:bg-accent hover:text-foreground">
          <WindowGlyph kind="minimize" />
        </button>
        <button
          type="button"
          aria-label={maximized ? t('Restaurar') : t('Maximizar')}
          title={maximized ? t('Restaurar') : t('Maximizar')}
          onClick={() => b.toggleMaximize()}
          className="grid h-full w-12 cursor-pointer place-items-center text-muted-foreground hover:bg-accent hover:text-foreground"
        >
          <WindowGlyph kind={maximized ? 'restore' : 'maximize'} />
        </button>
        <button type="button" aria-label={t('Fechar')} title={t('Fechar')} onClick={() => b.windowClose()} className="grid h-full w-12 cursor-pointer place-items-center text-muted-foreground hover:bg-danger-line hover:text-foreground">
          <WindowGlyph kind="close" />
        </button>
      </div>
    </header>
  )
}
