import { AnimatePresence, MotionConfig, motion } from 'motion/react'
import { FileUp } from 'lucide-react'
import { useEffect, useState } from 'react'
import { Outlet, useLocation, useNavigate } from 'react-router'
import { backend } from '@/backend'
import { t } from '@/i18n'
import { Toaster, toast } from 'sonner'
import { AskDialog } from '@/components/shared/ask-dialog'
import { MissingFilesDialog } from '@/components/shared/missing-files-dialog'
import { CrashReportDialog } from '@/components/shared/crash-report-dialog'
import { TooltipProvider } from '@/components/ui/tooltip'
import { useLauncher } from '@/store/launcher'
import { Sidebar } from './sidebar'
import { TitleBar } from './title-bar'

export function Providers({ children }: { children: React.ReactNode }) {
  const start = useLauncher((s) => s.start)
  useEffect(() => {
    void start()
  }, [start])
  return (
    <MotionConfig reducedMotion="user">
      <TooltipProvider delayDuration={150} skipDelayDuration={0}>
        {children}
        <AskDialog />
        <MissingFilesDialog />
        <CrashReportDialog />
        <Toaster
          theme="dark"
          position="bottom-right"
          offset={16}
          gap={8}
          toastOptions={{
            classNames: {
              toast: '!bg-popover !border-border-2 !text-foreground !rounded-lg !shadow-popover !font-sans',
              description: '!text-muted-foreground',
              success: '[&_[data-icon]]:!text-success-fg',
              error: '[&_[data-icon]]:!text-danger-fg',
              warning: '[&_[data-icon]]:!text-warning-fg',
              actionButton: '!bg-primary-fill !text-white !rounded-sm',
            },
          }}
        />
      </TooltipProvider>
    </MotionConfig>
  )
}

function hasFiles(e: DragEvent) {
  return Array.from(e.dataTransfer?.types ?? []).includes('Files')
}

type Dropped = { name: string; path: string }

function useMrpackDrop() {
  const [over, setOver] = useState(false)
  const importMrpack = useLauncher((s) => s.importMrpack)
  const importAdditions = useLauncher((s) => s.importAdditions)
  const selectServer = useLauncher((s) => s.selectServer)
  const navigate = useNavigate()
  useEffect(() => {
    const handle = async (all: Dropped[]) => {
      const additions = all.filter((f) => f.name.toLowerCase().endsWith('.oblyvium'))
      for (const f of additions) {
        const id = await importAdditions(f.path)
        if (id) navigate('/perfil?aba=mods')
      }
      const files = all.filter((f) => f.name.toLowerCase().endsWith('.mrpack'))
      if (files.length === 0 && additions.length === 0) {
        toast.warning(t('Solte um arquivo .mrpack ou .oblyvium'))
        return
      }
      for (const f of files) {
        const id = await importMrpack(f.path)
        if (id) {
          selectServer(id)
          navigate('/perfil')
        }
      }
    }
    const b = backend()
    if (b.watchFileDrops) {
      return b.watchFileDrops({
        over: setOver,
        drop: (paths, at) => {
          // Solto na área de "Seus mods": entrega para ela, que copia para a pasta do perfil.
          const zone = document.elementFromPoint(at.x, at.y)?.closest('[data-content-drop]')
          if (zone) zone.dispatchEvent(new CustomEvent('content-drop', { detail: paths }))
          else void handle(paths.map((path) => ({ name: path.split(/[\\/]/).pop() ?? path, path })))
        },
      })
    }
    let depth = 0
    const enter = (e: DragEvent) => {
      if (!hasFiles(e)) return
      e.preventDefault()
      depth++
      setOver(true)
    }
    const leave = (e: DragEvent) => {
      if (!hasFiles(e)) return
      depth = Math.max(0, depth - 1)
      if (depth === 0) setOver(false)
    }
    const overFn = (e: DragEvent) => {
      if (!hasFiles(e)) return
      e.preventDefault()
      if (e.dataTransfer) e.dataTransfer.dropEffect = 'copy'
    }
    const drop = (e: DragEvent) => {
      if (!hasFiles(e)) return
      e.preventDefault()
      depth = 0
      setOver(false)
      if ((e.target as Element | null)?.closest?.('[data-content-drop]')) return
      void handle(Array.from(e.dataTransfer?.files ?? []).map((f) => ({ name: f.name, path: b.pathForFile(f) })))
    }
    window.addEventListener('dragenter', enter)
    window.addEventListener('dragleave', leave)
    window.addEventListener('dragover', overFn)
    window.addEventListener('drop', drop)
    return () => {
      window.removeEventListener('dragenter', enter)
      window.removeEventListener('dragleave', leave)
      window.removeEventListener('dragover', overFn)
      window.removeEventListener('drop', drop)
    }
  }, [importMrpack, importAdditions, selectServer, navigate])
  return over
}

export function AppShell() {
  const location = useLocation()
  const dropping = useMrpackDrop()
  // Uma chave por seção para não animar a troca de abas internas.
  const key = location.pathname.split('/').slice(0, 3).join('/')
  return (
    <div className="relative flex h-full flex-col">
      {dropping && (
        <div className="pointer-events-none absolute inset-0 z-50 grid place-items-center bg-overlay p-6">
          <div className="flex flex-col items-center gap-3 rounded-lg border-2 border-dashed border-primary bg-card/90 px-10 py-8 text-center">
            <FileUp className="size-8 text-primary-light" />
            <span className="text-lg font-semibold">{t('Solte para importar')}</span>
          </div>
        </div>
      )}
      <TitleBar />
      <div className="flex min-h-0 flex-1">
        <Sidebar />
        <main id="conteudo" className="relative min-w-0 flex-1 overflow-y-auto">
          <AnimatePresence mode="wait" initial={false}>
            <motion.div
              key={key}
              initial={{ opacity: 0, y: 8 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -4 }}
              transition={{ duration: 0.18, ease: [0.2, 0.8, 0.2, 1] }}
              className="min-h-full"
            >
              <Outlet />
            </motion.div>
          </AnimatePresence>
        </main>
      </div>
    </div>
  )
}
