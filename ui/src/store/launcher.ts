import { toast } from 'sonner'
import { create, type StoreApi } from 'zustand'
import { persist } from 'zustand/middleware'
import { t, tn } from '@/i18n'
import { downloadDetail } from '@/lib/download-detail'
import { groupKey } from '@/lib/server-groups'
import { backend, UserError, type AdditionCounts, type AccountInfo, type CrashDraft, type FeedItem, type LaunchHandlers, type LogLine, type MissingFile, type ProfileInfo, type ServerInfo } from '@/backend'

// Estado da interface. Tudo que é do launcher (servidores, perfis, contas, config)
// mora no backend; aqui fica o espelho para a tela e o que só a UI precisa.

export type LaunchState = 'idle' | 'preparing' | 'running' | 'crashed'

/** O servidor mudou de versão do Minecraft e os mods do perfil foram desativados. */
function warnModsDisabled(notify: (n: Omit<Notice, 'id' | 'at' | 'read'>) => void, fileNames: string[]) {
  const names = fileNames.join(', ')
  toast.warning(t('Mods desativados pela nova versão do Minecraft'), { description: names })
  notify({ title: t('Mods desativados pela nova versão do Minecraft'), body: t('Reative em Mods quando tiverem versão nova: {names}', { names }), tone: 'warning', href: '/perfil?aba=mods' })
}

export type Task = {
  id: string
  title: string
  detail: string
  progress: number | null
  status: 'active' | 'done' | 'error'
  kind: 'game' | 'java' | 'content' | 'update'
  startedAt: number
  finishedAt?: number
}

export type Notice = {
  id: string
  title: string
  body: string
  tone: 'primary' | 'success' | 'warning' | 'danger'
  at: number
  read: boolean
  href?: string
  /** Seleciona este servidor ou modpack ao abrir o aviso. */
  select?: string
  link?: { url: string; label: string } | null
  image?: string | null
  feedId?: string
}

export type Ask = { title: string; body: string; confirm: string; cancel?: string; tone?: 'danger'; resolve: (ok: boolean) => void }

type Update =
  | { state: 'idle' | 'checking' | 'none' }
  | { state: 'available'; version: string }
  | { state: 'downloading'; version: string; percent: number }
  | { state: 'ready'; version: string }
  | { state: 'error'; message: string }

type State = {
  sidebarCollapsed: boolean
  /** A última versão (Vulkan, Leve) escolhida de cada servidor, pelo endereço. */
  variants: Record<string, string>
  boot: { phase: 'booting' | 'ready' | 'error'; message?: string; firstLaunch?: boolean }
  servers: ServerInfo[]
  serverId: string | null
  profiles: ProfileInfo[]
  profileId: string
  accounts: AccountInfo[]
  accountId: string | null
  launch: { state: LaunchState; status: string; progress: number | null; serverId: string | null; profileId: string | null; startedAt: number | null; crashReport: string | null; code: number | null }
  /** Jogos abertos pelo alvo (servidor oficial ou modpack do jogador), com a hora em que abriram. */
  games: Record<string, number>
  /** A saída de cada jogo aberto (e do último fechado), pelo alvo, com o perfil em que abriu. */
  consoles: Record<string, GameConsole>
  tasks: Task[]
  notifications: Notice[]
  update: Update
  contentRev: number
  ask: Ask | null
  crash: CrashDraft | null
  windowMaximized: boolean

  toggleSidebar: () => void
  start: () => Promise<void>
  refreshServers: () => void
  refreshProfiles: () => void
  refreshAccounts: () => void
  refreshInstances: () => Promise<void>
  installModpack: (projectId: string, title: string, versionId?: string) => Promise<string | null>
  /** Troca a versão de um modpack; true se terminou (false: falhou ou faltam arquivos do CurseForge). */
  /** `versionName` aparece na faixa "Atualizando para…" do modpack. */
  switchModpack: (id: string, title: string, versionId: string, versionName?: string) => Promise<boolean>
  /** Modpacks do jogador com versão nova, pelo id: o nome da versão. */
  packUpdates: Record<string, string>
  /** A troca de versão em andamento (a tarefa dela tem o progresso). */
  packSwitch: { id: string; to: string; taskId: string } | null
  setPackUpdate: (id: string, version: string | null) => void
  checkPackUpdates: () => Promise<void>
  /** Modpack do CurseForge esperando os arquivos que o jogador baixa no navegador; `switch`: troca de versão. */
  missing: { id: string; title: string; files: MissingFile[]; switch?: boolean } | null
  /** Sobe a cada fechamento da tela dos que faltam: a página do modpack recarrega o que falta. */
  missingClosed: number
  closeMissing: () => void
  openMissing: (m: { id: string; title: string; files: MissingFile[]; switch?: boolean }) => void
  /** `onTask` recebe o id da tarefa quando ela aparece, para quem quer mostrar o andamento. */
  importMrpack: (file?: string, onTask?: (taskId: string) => void) => Promise<string | null>
  reportLog: (serverId: string, profileId: string) => Promise<void>
  importAdditions: (file?: string) => Promise<string | null>
  selectServer: (id: string) => void
  selectProfile: (id: string) => void
  selectAccount: (id: string) => Promise<void>
  bumpContent: () => void
  updateLauncher: () => void
  launchGame: () => Promise<void>
  /** Encerra o jogo (ou para a abertura) do alvo; sem alvo, o selecionado. */
  stopGame: (target?: string | null) => void
  verifyFiles: () => Promise<void>
  /** Baixa o servidor selecionado antes do primeiro Jogar (fim das boas-vindas); o Jogar assume se clicarem no meio. */
  prefetchServer: () => Promise<void>
  addTask: (t: Omit<Task, 'id' | 'startedAt' | 'status'> & { id?: string }) => string
  patchTask: (id: string, p: Partial<Task>) => void
  clearTasks: () => void
  notify: (n: Omit<Notice, 'id' | 'at' | 'read'>) => void
  markAllRead: () => void
  clearNotifications: () => void
  confirm: (o: Omit<Ask, 'resolve'>) => Promise<boolean>
  closeAsk: (ok: boolean) => void
  closeCrash: () => void
  sendCrash: (description: string) => Promise<boolean>
  showError: (err: unknown, fallbackTitle?: string) => void
}

const uid = () => Math.random().toString(36).slice(2, 10)
/** A última troca de servidor a caminho do Rust: Jogar e Verificar logo depois de trocar esperam por ela. */
let lastSelect: Promise<unknown> = Promise.resolve()
let verifying = false
/** Um Jogar por vez: os awaits antes do estado 'preparing' deixam o botão clicável. */
let launching = false
const MAX_LOGS = 5000

function clock() {
  return new Date().toLocaleTimeString('pt-BR', { hour12: false })
}

// Linhas do log4j: "[12:00:00] [Render thread/WARN]: ..." ou "[main/INFO]: ...".
const LEVEL = /\/(INFO|WARN|ERROR|DEBUG|FATAL)\]/
function toLogLine(stream: 'stdout' | 'stderr', line: string): LogLine {
  const m = LEVEL.exec(line)
  const level = m ? (m[1] === 'FATAL' ? 'ERROR' : (m[1] as LogLine['level'])) : stream === 'stderr' ? 'ERROR' : 'INFO'
  return { t: clock(), level, msg: line }
}

/** Versões novas de modpack já avisadas nesta sessão. */
const announcedPacks = new Set<string>()
let feedTimer: number | null = null
let cancelPending = false
let pendingLogs: Record<string, LogLine[]> = {}
let logFlush: number | null = null

/** A saída de um jogo, guardada pelo alvo: com vários jogos abertos, cada um tem a sua. */
export type GameConsole = { profile: ProfileInfo | null; lines: LogLine[] }

export const useLauncher = create<State>()(
  persist(
    (set, get) => ({
      sidebarCollapsed: false,
      variants: {},
      boot: { phase: 'booting' },
      servers: [],
      serverId: null,
      profiles: [],
      profileId: 'padrao',
      accounts: [],
      accountId: null,
      launch: { state: 'idle', status: '', progress: null, serverId: null, profileId: null, startedAt: null, crashReport: null, code: null },
      games: {},
      consoles: {},
      tasks: [],
      notifications: [],
      update: { state: 'idle' },
      contentRev: 0,
      ask: null,
      missing: null,
      packUpdates: {},
      packSwitch: null,
      missingClosed: 0,
      closeMissing: () => set((s) => ({ missing: null, missingClosed: s.missingClosed + 1 })),
      openMissing: (m) => set({ missing: m }),
      crash: null,
      windowMaximized: false,

      toggleSidebar: () => set((s) => ({ sidebarCollapsed: !s.sidebarCollapsed })),

      start: async () => {
        if (get().boot.phase === 'ready') return
        const b = backend()
        let res
        try {
          res = await b.boot()
        } catch {
          res = { ok: false as const, message: 'O launcher não conseguiu iniciar. Feche e abra de novo.' }
        }
        if (!res.ok) {
          set({ boot: { phase: 'error', message: res.message } })
          return
        }
        get().refreshServers()
        get().refreshAccounts()
        set({ boot: { phase: 'ready', firstLaunch: res.firstLaunch } })
        void get().checkPackUpdates()
        void reattachGames(set, get)
        void b
          .pendingCrashReport()
          .then((crash) => crash && !get().crash && set({ crash }))
          .catch(() => undefined)

        b.onWindowMaximized((maximized) => set({ windowMaximized: maximized }))
        let announced = ''
        b.onUpdate((e) => {
          const cur = get().update
          if (cur.state === 'downloading' && (e.kind === 'checking' || e.kind === 'available' || e.kind === 'none')) return
          if (e.kind === 'checking') set({ update: { state: 'checking' } })
          else if (e.kind === 'none') set({ update: { state: 'none' } })
          else if (e.kind === 'available') {
            set({ update: { state: 'available', version: e.version } })
            if (announced !== e.version) {
              announced = e.version
              get().notify({ title: t('Atualização {v} disponível', { v: e.version }), body: t('Atualize o launcher para jogar.'), tone: 'primary', href: '/configuracoes?aba=sobre' })
            }
          } else if (e.kind === 'progress') {
            if (cur.state === 'downloading') set({ update: { ...cur, percent: e.percent } })
            get().patchTask('launcher-update', { progress: e.percent })
          } else if (e.kind === 'ready') {
            set({ update: { state: 'ready', version: e.version } })
            get().patchTask('launcher-update', { status: 'done', progress: 100, detail: t('Pronta para instalar'), finishedAt: Date.now() })
            Promise.resolve(b.installUpdate()).catch((err) => get().showError(err))
          } else if (e.kind === 'error') {
            if (cur.state === 'downloading') get().patchTask('launcher-update', { status: 'error', detail: t('Falha no download'), finishedAt: Date.now() })
            set({ update: { state: 'error', message: e.message } })
          }
        })

        const poll = async () => {
          const items = await b.pollFeed()
          const known = new Set(get().notifications.map((n) => n.feedId).filter(Boolean))
          const fresh = items.filter((i) => !known.has(i.id))
          if (fresh.length) {
            set((s) => ({ notifications: [...fresh.map(fromFeed), ...s.notifications].slice(0, 40) }))
            const top = fresh[fresh.length - 1]
            toast(top.title, { description: top.body || undefined })
          }
        }
        void poll()
        if (feedTimer == null) feedTimer = window.setInterval(poll, 5 * 60 * 1000)
      },

      refreshServers: () => {
        const b = backend()
        const servers = b.servers()
        const selected = b.selectedServerId()
        const serverId = servers.some((x) => x.id === selected) ? selected : (servers.find((x) => x.main) ?? servers[0])?.id ?? null
        set({ servers, serverId })
        get().refreshProfiles()
      },
      refreshProfiles: () => {
        const { serverId } = get()
        if (!serverId) return
        const b = backend()
        set({ profiles: b.profiles(serverId), profileId: b.selectedProfileId(serverId) })
      },
      refreshAccounts: () => {
        const b = backend()
        set({ accounts: b.accounts(), accountId: b.selectedAccountId() })
      },
      refreshInstances: async () => {
        await backend().reloadInstances()
        get().refreshServers()
      },
      installModpack: async (projectId, title, versionId) => {
        const taskId = get().addTask({ title, detail: t('Preparando'), progress: null, kind: 'content' })
        try {
          const id = await backend().installModpack(
            projectId,
            {
              onStatus: (text) => get().patchTask(taskId, { detail: text }),
              onProgress: (percent) => get().patchTask(taskId, { progress: percent }),
            },
            versionId,
          )
          const files = await backend().modpackMissing(id)
          if (files.length > 0) {
            get().patchTask(taskId, { status: 'done', progress: 100, detail: t('Faltam {n} arquivos', { n: files.length }), finishedAt: Date.now() })
            set({ missing: { id, title, files } })
            return null
          }
          get().patchTask(taskId, { status: 'done', progress: 100, detail: t('Modpack criado'), finishedAt: Date.now() })
          get().refreshServers()
          toast.success(t('{title} instalado', { title }), { description: t('O modpack apareceu na barra lateral.') })
          return id
        } catch (err) {
          get().patchTask(taskId, { status: 'error', detail: err instanceof UserError ? err.message : t('Falhou'), finishedAt: Date.now() })
          get().showError(err, 'Não foi possível instalar o modpack')
          return null
        }
      },
      setPackUpdate: (id, version) =>
        set((s) => {
          const { [id]: _, ...rest } = s.packUpdates
          return { packUpdates: version ? { ...rest, [id]: version } : rest }
        }),
      checkPackUpdates: async () => {
        // Um por vez: são chamadas ao Modrinth e ao CurseForge.
        for (const p of get().servers.filter((x) => x.kind === 'instance')) {
          const v = await backend().instanceVersions(p.id).catch(() => null)
          if (!v) continue
          const update = v.update && !v.switching ? v.update.name : null
          get().setPackUpdate(p.id, update)
          if (update && !announcedPacks.has(`${p.id}@${update}`)) {
            announcedPacks.add(`${p.id}@${update}`)
            get().notify({ title: t('Versão nova de {name}', { name: p.name }), body: t('{version} está disponível. Abra o modpack para atualizar.', { version: update }), tone: 'primary', href: '/', select: p.id })
          }
        }
      },
      switchModpack: async (id, title, versionId, versionName) => {
        const taskId = get().addTask({ title, detail: t('Preparando'), progress: null, kind: 'content' })
        set({ packSwitch: { id, to: versionName ?? '', taskId } })
        try {
          const files = await backend().switchModpack(id, versionId, {
            onStatus: (text) => get().patchTask(taskId, { detail: text }),
            onProgress: (percent) => get().patchTask(taskId, { progress: percent }),
          })
          get().refreshServers()
          if (files.length > 0) {
            get().patchTask(taskId, { status: 'done', progress: 100, detail: t('Faltam {n} arquivos', { n: files.length }), finishedAt: Date.now() })
            set({ missing: { id, title, files, switch: true } })
            return false
          }
          get().patchTask(taskId, { status: 'done', progress: 100, detail: t('Versão trocada'), finishedAt: Date.now() })
          get().setPackUpdate(id, null)
          toast.success(t('Versão trocada'))
          return true
        } catch (err) {
          get().patchTask(taskId, { status: 'error', detail: err instanceof UserError ? err.message : t('Falhou'), finishedAt: Date.now() })
          get().showError(err, 'Não foi possível trocar a versão')
          return false
        } finally {
          set({ packSwitch: null })
        }
      },
      importAdditions: async (file) => {
        const b = backend()
        const chosen = file ?? (await b.pickAdditions())
        if (!chosen) return null
        let info
        try {
          info = await b.describeAdditions(chosen)
        } catch (err) {
          get().showError(err, 'Pacote inválido')
          return null
        }
        if (!info.available) {
          toast.error(t('Modpack não disponível'), { description: t('Este pacote é do {name}, que não está no seu launcher.', { name: info.serverName }) })
          return null
        }
        if (anyBusy(get())) {
          toast.warning(t('Jogo aberto'), { description: t('Feche o jogo antes de importar as adições.') })
          return null
        }
        const body = [
          t('Entra no perfil atual do {name}: {parts}.', { name: info.serverName, parts: countsText(info.counts) }),
          t('Arquivos com o mesmo nome são substituídos. Mods que a staff bloqueia são desativados ao jogar.'),
          info.mcMismatch ? t('O pacote foi feito para o Minecraft {mc}; alguns mods podem não funcionar.', { mc: info.minecraft ?? '' }) : '',
        ].filter(Boolean).join(' ')
        const ok = await get().confirm({ title: t('Adicionar ao {name}?', { name: info.serverName }), body, confirm: t('Adicionar') })
        if (!ok) return null
        const taskId = get().addTask({ title: t('Adições · {name}', { name: info.serverName }), detail: t('Importando'), progress: null, kind: 'content' })
        try {
          const id = await b.importAdditions(chosen, { onStatus: () => undefined, onProgress: (percent) => get().patchTask(taskId, { progress: percent }) })
          get().patchTask(taskId, { status: 'done', progress: 100, detail: t('Adições importadas'), finishedAt: Date.now() })
          get().selectServer(id)
          get().bumpContent()
          toast.success(t('Adições importadas'), { description: countsText(info.counts) })
          return id
        } catch (err) {
          get().patchTask(taskId, { status: 'error', detail: err instanceof UserError ? err.message : t('Falhou'), finishedAt: Date.now() })
          get().showError(err, 'Não foi possível importar as adições')
          return null
        }
      },
      reportLog: async (serverId, profileId) => {
        try {
          const crash = await backend().prepareLogReport(serverId, profileId)
          set({ crash })
        } catch (err) {
          get().showError(err, 'Relatório não enviado')
        }
      },
      importMrpack: async (file, onTask) => {
        // Arquivo solto na janela: a tarefa aparece na hora. Pelo seletor, só depois de escolher (cancelar não cria nada).
        let taskId: string | null = file ? get().addTask({ title: t('Importando modpack'), detail: t('Preparando'), progress: null, kind: 'content' }) : null
        if (taskId) onTask?.(taskId)
        try {
          const id = await backend().importMrpack({
            onStatus: (text) => {
              if (taskId == null) {
                taskId = get().addTask({ title: t('Importando modpack'), detail: text, progress: null, kind: 'content' })
                onTask?.(taskId)
              }
              else get().patchTask(taskId, { detail: text })
            },
            onProgress: (percent) => taskId && get().patchTask(taskId, { progress: percent }),
          }, file)
          if (taskId) get().patchTask(taskId, { status: 'done', progress: 100, detail: t('Modpack criado'), finishedAt: Date.now() })
          if (id) get().refreshServers()
          return id
        } catch (err) {
          if (taskId) get().patchTask(taskId, { status: 'error', detail: err instanceof UserError ? err.message : t('Falhou'), finishedAt: Date.now() })
          get().showError(err, 'Não foi possível importar o modpack')
          return null
        }
      },

      selectServer: (id) => {
        if (id === get().serverId) return
        if (!canSwitch(get())) {
          toast.warning(t('Jogo aberto'), { description: t('Troque de servidor depois de fechar o jogo.') })
          return
        }
        try {
          lastSelect = Promise.resolve(backend().selectServer(id)).catch((err) => selectFailed(get, err))
          // Guarda também a versão de que se sai: a que veio marcada ao abrir nunca passou por aqui.
          const picked = [get().serverId, id].flatMap((x) => get().servers.find((s) => s.id === x && s.kind === 'official') ?? [])
          set((s) => ({ serverId: id, variants: { ...s.variants, ...Object.fromEntries(picked.map((x) => [groupKey(x), x.id])) } }))
          get().refreshProfiles()
        } catch (err) {
          get().showError(err)
        }
      },
      selectProfile: (id) => {
        const { serverId } = get()
        if (!serverId || id === get().profileId) return
        try {
          lastSelect = Promise.resolve(backend().selectProfile(serverId, id)).catch((err) => selectFailed(get, err))
          set({ profileId: id })
        } catch (err) {
          get().showError(err)
        }
      },
      selectAccount: async (id) => {
        const b = backend()
        b.selectAccount(id)
        get().refreshAccounts()
        const acc = get().accounts.find((a) => a.id === id)
        const ok = await b.validateSelectedAccount()
        if (!ok) toast.warning(t('A sessão de {name} expirou', { name: acc?.name ?? '' }), { description: t('Entre de novo com a Microsoft para jogar.') })
        else if (acc) toast(t('Conta trocada para {name}', { name: acc.name }))
      },

      bumpContent: () => set((s) => ({ contentRev: s.contentRev + 1 })),

      updateLauncher: () => {
        const u = get().update
        if (u.state === 'ready') {
          Promise.resolve(backend().installUpdate()).catch((err) => get().showError(err))
          return
        }
        if (u.state !== 'available') return
        set({ update: { state: 'downloading', version: u.version, percent: 0 } })
        get().addTask({ id: 'launcher-update', title: `Launcher ${u.version}`, detail: t('Baixando atualização'), progress: 0, kind: 'update' })
        backend().downloadUpdate()
      },

      launchGame: async () => {
        if (launching) return
        launching = true
        try {
          if (!(await selectionSettled(get))) return
          const s = get()
          // O core decide se outro jogo aberto impede este (a opção de vários jogos); aqui só a abertura em andamento.
          if (s.launch.state === 'preparing' || (s.serverId != null && s.serverId in s.games)) return
          if (verifying) {
            toast(t('Aguarde'), { description: t('Outra tarefa está em andamento.') })
            return
          }
          const askUpdate = async () => {
            const u = get().update
            if (u.state !== 'available' && u.state !== 'ready') return
            const ok = await get().confirm({
              title: t('Atualize o launcher para jogar'),
              body: t('A versão {v} do launcher é obrigatória para entrar no servidor. Ao atualizar, o launcher baixa a versão nova e reabre.', { v: u.version }),
              confirm: t('Atualizar'),
              cancel: t('Agora não'),
            })
            if (ok) get().updateLauncher()
          }
          if (s.update.state === 'downloading') {
            toast(t('Atualizando o launcher'), { description: t('Aguarde o download terminar para jogar.') })
            return
          }
          if (s.update.state === 'available' || s.update.state === 'ready') return askUpdate()
          if (!s.accountId) {
            toast.warning(t('Entre em uma conta'), { description: t('Adicione uma conta para jogar.') })
            return
          }
          if (s.serverId && (await backend().vulkanProblem(s.serverId).catch(() => null))) {
            const leve = lightServer(s.servers)
            const go = await get().confirm({
              title: t('Sua placa de vídeo não roda Vulkan'),
              body: leve ? t('O Windows não tem o Vulkan instalado para a sua placa de vídeo, então este modpack não abre. Use o {leve}, que roda em OpenGL.', { leve: leve.name }) : t('O Windows não tem o Vulkan instalado para a sua placa de vídeo, então este modpack não abre. Escolha um modpack OpenGL.'),
              confirm: leve ? t('Trocar para o {leve}', { leve: leve.name }) : t('Entendi'),
            })
            if (go && leve) get().selectServer(leve.id)
            return
          }
          const low = s.serverId ? await backend().memoryWarning(s.serverId, s.profileId).catch(() => null) : null
          if (low) {
            const gb = (mb: number) => `${(mb / 1024).toFixed(1).replace('.', ',')} GB`
            const go = await get().confirm({
              title: t('Memória do PC quase cheia'),
              body: t('O Windows tem {free} livres e o jogo precisa de {need}. Feche programas pesados ou diminua a RAM do jogo nas configurações do modpack, senão o jogo e o launcher podem fechar sozinhos.', { free: gb(low.freeMb), need: gb(low.needMb) }),
              confirm: t('Jogar mesmo assim'),
              cancel: t('Cancelar'),
              tone: 'danger',
            })
            if (!go) return
          }
          cancelPending = false
          set((st) => ({ launch: { ...st.launch, serverId: s.serverId, profileId: s.profileId, state: 'preparing', status: t('Procurando atualização do launcher…'), progress: null } }))
          const check = await backend().checkForUpdateNow()
          if (cancelPending) {
            set((st) => ({ launch: { ...st.launch, state: 'idle', status: '', progress: null } }))
            return
          }
          if (check === 'update') {
            set((st) => ({ launch: { ...st.launch, state: 'idle', status: '', progress: null } }))
            return askUpdate()
          }
          const serv = s.servers.find((x) => x.id === s.serverId)
          const gameTitle = t('{name} · arquivos do jogo', { name: serv?.name ?? '' })
          const taskId = get().addTask({ title: gameTitle, detail: t('Preparando'), progress: null, kind: 'game' })
          const key = s.serverId ?? ''
          const game = gameEvents(set, get, key)
          set((st) => ({
            launch: { state: 'preparing', status: t('Preparando…'), progress: null, serverId: s.serverId, profileId: s.profileId, startedAt: null, crashReport: null, code: null },
            // Fica a saída dos jogos ainda abertos; a dos já fechados sai.
            consoles: { ...Object.fromEntries(Object.entries(st.consoles).filter(([id]) => id in st.games)), [key]: { profile: s.profiles.find((p) => p.id === s.profileId) ?? null, lines: [] } },
          }))
          let started = false
          let filesDone = false
          try {
            const ok = await backend().launch({
              onStatus: (text) => {
                set((st) => ({ launch: { ...st.launch, status: text } }))
                if (!filesDone) get().patchTask(taskId, { detail: text })
              },
              onProgress: (p) => {
                const { phase, percent } = p
                const detail = downloadDetail(p)
                set((st) => ({ launch: { ...st.launch, progress: percent } }))
                if (phase === 'java') get().patchTask(taskId, { title: 'Java', detail: detail ?? t('Baixando Java'), progress: percent })
                else if (!filesDone) get().patchTask(taskId, { title: gameTitle, progress: percent, ...(detail ? { detail } : {}) })
              },
              onBlocked: (items) => {
                const names = items.map((i) => i.title).join(', ')
                toast.warning(t('Conteúdo bloqueado foi desativado'), { description: names })
                get().notify({ title: t('Conteúdo bloqueado pela staff'), body: t('Desativado neste perfil: {names}', { names }), tone: 'warning', href: '/perfil?aba=mods' })
              },
              onModsDisabled: (fileNames) => warnModsDisabled(get().notify, fileNames),
              onLog: (l) => {
                if (!filesDone) {
                  filesDone = true
                  get().patchTask(taskId, { status: 'done', progress: 100, detail: t('Arquivos verificados'), finishedAt: Date.now() })
                }
                game.onLog(l)
              },
              onStarted: () => {
                started = true
                game.onStarted(Date.now())
                toast.success(t('{name} aberto', { name: serv?.name ?? 'Minecraft' }))
              },
              onExit: (r) => {
                // Jogo parado antes da primeira linha de log: a tarefa não pode ficar "Iniciando o jogo.." para sempre.
                if (!filesDone) get().patchTask(taskId, { status: 'done', progress: 100, detail: t('Arquivos verificados'), finishedAt: Date.now() })
                filesDone = true
                game.onExit(r)
              },
              askDownloadJava: ({ major }) =>
                get().confirm({
                  title: t('Instalar Java {n}?', { n: major }),
                  body: t('Este servidor precisa do Java {n}, que não foi encontrado no computador. O launcher pode baixar uma versão compatível (Temurin) agora.', { n: major }),
                  confirm: t('Baixar Java'),
                  cancel: t('Agora não'),
                }),
            })
            if (!ok) {
              get().patchTask(taskId, { status: 'error', detail: t('Cancelado'), finishedAt: Date.now() })
              get().refreshServers()
              set((st) => ({ launch: { ...st.launch, state: 'idle', status: '', progress: null } }))
            } else if (!started && get().launch.state === 'preparing') {
              set((st) => ({ launch: { ...st.launch, status: t('Abrindo o jogo…'), progress: null } }))
            }
          } catch (err) {
            get().patchTask(taskId, { status: 'error', detail: err instanceof UserError ? err.message : t('Falhou'), finishedAt: Date.now() })
            set((st) => ({ launch: { ...st.launch, state: 'idle', status: '', progress: null } }))
            get().showError(err, 'Não foi possível abrir o jogo')
            offerFailureReport(set)
          }
        } finally {
          launching = false
        }
      },
      stopGame: (target) => {
        const id = target ?? get().serverId
        const { launch } = get()
        if (launch.state === 'preparing' && launch.serverId === id) {
          cancelPending = true
          if (get().ask) get().closeAsk(false)
        }
        backend().stop(id ?? undefined)
      },

      verifyFiles: async () => {
        // Um Verificar/Reparar por vez: o segundo clique (de outro item da barra, por exemplo) é ignorado.
        if (verifying || launching || anyBusy(get())) return
        verifying = true
        if (!(await selectionSettled(get))) {
          verifying = false
          return
        }
        const serv = get().servers.find((x) => x.id === get().serverId)
        const taskId = get().addTask({ title: t('{name} · verificação', { name: serv?.name ?? '' }), detail: t('Verificando arquivos'), progress: null, kind: 'game' })
        let fixed = 0
        try {
          const ran = await backend().verifyFiles({
            onStatus: (text) => get().patchTask(taskId, { detail: text }),
            onProgress: ({ percent, files }) => {
              fixed += files ?? 0
              get().patchTask(taskId, { progress: percent })
            },
            onModsDisabled: (fileNames) => warnModsDisabled(get().notify, fileNames),
          })
          if (!ran) {
            // O Rust recusou (outra tarefa em andamento) ou o jogador cancelou.
            get().patchTask(taskId, { status: 'error', detail: t('Cancelado'), finishedAt: Date.now() })
            return
          }
          const done = fixed > 0 ? tn(fixed, '{n} arquivo corrigido', '{n} arquivos corrigidos') : t('Tudo certo')
          get().patchTask(taskId, { status: 'done', progress: 100, detail: done, finishedAt: Date.now() })
          toast.success(done, { description: t('Tudo pronto para jogar.') })
        } catch (err) {
          get().patchTask(taskId, { status: 'error', detail: t('Falhou'), finishedAt: Date.now() })
          get().showError(err, 'Não foi possível verificar os arquivos')
          offerFailureReport(set)
        } finally {
          verifying = false
        }
      },

      prefetchServer: async () => {
        if (!(await selectionSettled(get))) return
        const id = get().serverId
        const serv = get().servers.find((x) => x.id === id)
        if (!id || !serv) return
        // A tarefa só aparece se algo for baixado: com tudo no disco, o jogador não vê nada.
        let taskId: string | null = null
        const patch = (p: Partial<Task>) => taskId && get().patchTask(taskId, p)
        try {
          const ran = await backend().prefetchServer(id, (p) => {
            taskId ??= get().addTask({ title: t('{name} · download', { name: serv.name }), detail: '', progress: null, kind: 'game' })
            patch({ progress: p.percent, detail: downloadDetail(p) ?? t('Baixando arquivos') })
          })
          patch({ status: 'done', progress: 100, detail: ran ? t('Pronto para jogar') : t('Continua no Jogar'), finishedAt: Date.now() })
        } catch (err) {
          // O Jogar baixa de novo o que faltar: o erro fica só na tarefa.
          console.error('[prefetch]', err)
          patch({ status: 'error', detail: t('Falhou'), finishedAt: Date.now() })
        }
      },

      addTask: (task) => {
        const id = task.id ?? uid()
        set((s) => ({ tasks: [{ ...task, id, status: 'active' as const, startedAt: Date.now() }, ...s.tasks.filter((x) => x.id !== id)].slice(0, 50) }))
        return id
      },
      patchTask: (id, p) => set((s) => ({ tasks: s.tasks.map((x) => (x.id === id ? { ...x, ...p } : x)) })),
      clearTasks: () => set((s) => ({ tasks: s.tasks.filter((x) => x.status === 'active') })),

      notify: (n) => set((s) => ({ notifications: [{ ...n, id: uid(), at: Date.now(), read: false }, ...s.notifications].slice(0, 40) })),
      markAllRead: () => {
        const ids = get()
          .notifications.filter((n) => !n.read && n.feedId)
          .map((n) => n.feedId!)
        if (ids.length) backend().markFeedSeen(ids)
        set((s) => ({ notifications: s.notifications.map((n) => ({ ...n, read: true })) }))
      },
      clearNotifications: () => {
        get().markAllRead()
        set({ notifications: [] })
      },

      confirm: (o) =>
        new Promise<boolean>((resolve) => {
          get().ask?.resolve(false)
          set({ ask: { ...o, resolve } })
        }),
      closeAsk: (ok) => {
        get().ask?.resolve(ok)
        set({ ask: null })
      },
      closeCrash: () => {
        if (!get().crash?.manual) void backend().dismissCrashReport().catch(() => undefined)
        set({ crash: null })
      },
      sendCrash: async (description) => {
        const crash = get().crash
        if (crash == null) return false
        try {
          await backend().sendCrashReport(crash, description)
          void backend().dismissCrashReport().catch(() => undefined)
          set({ crash: null })
          toast.success(t('Relatório enviado'), { description: t('A staff vai olhar. Obrigado!') })
          return true
        } catch (err) {
          get().showError(err, 'Relatório não enviado')
          return false
        }
      },
      showError: (err, fallbackTitle = 'Algo deu errado') => {
        if (!(err instanceof UserError)) console.error(err)
        const title = err instanceof UserError ? err.title : t(fallbackTitle)
        const description = err instanceof Error && err.message ? err.message : t('Tente de novo; se continuar, envie o relatório para a staff.')
        toast.error(title, { description, action: { label: t('Precisa de ajuda?'), onClick: () => void askForHelp(title, description) } })
      },
    }),
    {
      name: 'oblyvium-ui',
      version: 2,
      migrate: () => ({ sidebarCollapsed: false, variants: {} }),
      partialize: (s) => ({ sidebarCollapsed: s.sidebarCollapsed, variants: s.variants }),
    },
  ),
)

/** A saída e o fim de um jogo aberto: o Jogar e a volta depois de um reload da janela usam os mesmos. */
function gameEvents(set: StoreApi<State>['setState'], get: StoreApi<State>['getState'], key: string): Pick<LaunchHandlers, 'onLog' | 'onExit'> & { onStarted: (at: number) => void } {
  return {
    onLog: ({ stream, line }) => {
      ;(pendingLogs[key] ??= []).push(toLogLine(stream, line))
      if (logFlush == null) {
        logFlush = window.setTimeout(() => {
          const add = pendingLogs
          pendingLogs = {}
          logFlush = null
          set((st) => {
            const consoles = { ...st.consoles }
            for (const [id, lines] of Object.entries(add)) {
              const c = consoles[id]
              if (c) consoles[id] = { ...c, lines: [...c.lines, ...lines].slice(-MAX_LOGS) }
            }
            return { consoles }
          })
        }, 120)
      }
    },
    onStarted: (at) =>
      set((st) => ({
        launch: st.launch.serverId === key ? { ...st.launch, state: 'running', status: t('Jogando'), progress: null, startedAt: at } : st.launch,
        games: { ...st.games, [key]: at },
      })),
    onExit: ({ code, started: wasStarted, crashReport, stoppedByPlayer }) => {
      const crashed = code !== 0 && code != null && !stoppedByPlayer
      void get().refreshInstances().catch(() => undefined) // relê o tempo de jogo gravado (modpack ou servidor oficial)
      set((st) => ({
        launch: st.launch.serverId === key ? { ...st.launch, state: crashed ? 'crashed' : 'idle', status: '', progress: null, code, crashReport } : st.launch,
        games: Object.fromEntries(Object.entries(st.games).filter(([id]) => id !== key)),
        consoles: st.consoles[key]
          ? { ...st.consoles, [key]: { ...st.consoles[key], lines: [...st.consoles[key].lines, { t: clock(), level: crashed ? 'ERROR' : 'INFO', msg: t('Processo encerrado com código {code}', { code: code ?? '?' }) }] } }
          : st.consoles,
      }))
      if (crashed) {
        toast.error(wasStarted ? t('O jogo fechou inesperadamente') : t('O jogo não abriu'), { description: t('Veja os detalhes no console.') })
        get().notify({ title: t('O jogo fechou (código {code})', { code: code ?? '?' }), body: crashReport ? t('Um relatório de erro foi gerado.') : t('Veja o console para a causa.'), tone: 'danger', href: '/console' })
        void backend()
          .prepareCrashReport()
          .then((crash) => crash && set({ crash }))
          .catch(() => undefined)
      } else if (wasStarted) {
        void backend()
          .prepareCrashReport()
          .then((crash) => crash && set({ crash }))
          .catch(() => undefined)
      }
    },
  }
}

/** O Rust recusou a troca de modpack ou de perfil: mostra o motivo e a tela volta ao que está escolhido lá. */
async function selectFailed(get: StoreApi<State>['getState'], err: unknown) {
  get().showError(err)
  // Relê os modpacks: o motivo comum é a pasta apagada por fora, e ele sai da barra.
  await get().refreshInstances().catch(() => get().refreshServers())
}

/** Espera a última troca chegar ao Rust; `false` se ela falhou e a seleção voltou (o clique era para outro alvo). */
async function selectionSettled(get: StoreApi<State>['getState']) {
  const { serverId, profileId } = get()
  await lastSelect
  return get().serverId === serverId && get().profileId === profileId
}

/** Depois de um reload da janela: os jogos abertos voltam para a tela, e a abertura em andamento é esperada até virar jogo. */
export async function reattachGames(set: StoreApi<State>['setState'], get: StoreApi<State>['getState']) {
  const b = backend()
  // Antes da lista: uma abertura que vira jogo entre as duas chamadas não se perde.
  const target = await b.preparingTarget().catch(() => null)
  await attachOpenGames(set, get)
  if (target == null || target in get().games) return
  cancelPending = false
  set((st) => ({ launch: { ...st.launch, state: 'preparing', status: t('Preparando…'), progress: null, serverId: target, profileId: b.selectedProfileId(target), startedAt: null } }))
  // shortcut: sem o progresso do download, porque o canal dele morreu no reload; trocar o canal da abertura se fizer falta.
  while ((await b.preparingTarget().catch(() => null)) === target) await new Promise((r) => setTimeout(r, 1000))
  await attachOpenGames(set, get, target)
  if (target in get().games) return
  set((st) => ({ launch: { ...st.launch, state: 'idle', status: '', progress: null } }))
  if (cancelPending) return
  toast.warning(t('O jogo não abriu'), { description: t('Clique em Jogar para tentar de novo.') })
  offerFailureReport(set)
}

async function attachOpenGames(set: StoreApi<State>['setState'], get: StoreApi<State>['getState'], only?: string) {
  const b = backend()
  let last: { target: string; profileId: string | null; startedAtMs: number } | null = null
  for (const target of await b.openGames().catch(() => [] as string[])) {
    if (only != null && target !== only) continue
    // O console existe antes: linhas que chegam junto com a resposta não se perdem.
    set((st) => ({ consoles: { ...st.consoles, [target]: { profile: null, lines: [] } } }))
    const game = gameEvents(set, get, target)
    // O fim pode chegar antes da resposta: aí o jogo não volta como aberto.
    let exited = false
    const onExit: typeof game.onExit = (r) => {
      exited = true
      game.onExit(r)
    }
    const open = await b.reattachGame(target, { onLog: game.onLog, onExit, onStarted: () => game.onStarted(Date.now()) }).catch(() => null)
    if (!open) {
      set((st) => ({ consoles: Object.fromEntries(Object.entries(st.consoles).filter(([id]) => id !== target)) }))
      continue
    }
    const profile = open.profileId ? (b.profiles(target).find((p) => p.id === open.profileId) ?? null) : null
    set((st) => ({
      games: exited ? st.games : { ...st.games, [target]: open.startedAtMs },
      consoles: { ...st.consoles, [target]: { profile, lines: [...open.lines.map((l) => toLogLine(l.stream, l.line)), ...(st.consoles[target]?.lines ?? [])].slice(-MAX_LOGS) } },
    }))
    if (!exited && (!last || open.startedAtMs > last.startedAtMs)) last = open
  }
  // O console e a barra focam o último aberto, como antes do reload.
  const focus = last
  if (focus && focus.target in get().games)
    set((st) => ({ launch: { ...st.launch, state: 'running', status: t('Jogando'), progress: null, serverId: focus.target, profileId: focus.profileId, startedAt: focus.startedAtMs } }))
}

function offerFailureReport(set: (p: { crash: CrashDraft }) => void) {
  void backend()
    .prepareLaunchFailureReport()
    .then((crash) => crash && set({ crash }))
    .catch(() => undefined)
}

function fromFeed(i: FeedItem): Notice {
  const tone = i.type === 'maintenance' ? 'warning' : i.type === 'event' ? 'success' : 'primary'
  return { id: uid(), feedId: i.id, title: i.title, body: i.body, tone, at: i.startsAtMs, read: false, link: i.link, image: i.image }
}

export function countsText(c: AdditionCounts) {
  return [
    c.mods && tn(c.mods, '{n} mod', '{n} mods'),
    c.resourcepacks && tn(c.resourcepacks, '{n} resource pack', '{n} resource packs'),
    c.shaders && tn(c.shaders, '{n} shader', '{n} shaders'),
    c.configs && tn(c.configs, '{n} arquivo de config', '{n} arquivos de config'),
    c.options && t('opções do jogo'),
  ]
    .filter(Boolean)
    .join(', ')
}

/** O servidor OpenGL "leve": o que roda em PC sem Vulkan. */
export function lightServer(servers: ServerInfo[]) {
  return servers.find((x) => x.group === 'OpenGL' && x.id.toLowerCase().includes('leve'))
}

/** Copia o erro (com a versão do launcher) e abre o Discord da distribuição, para o jogador colar no canal de ajuda. */
export async function askForHelp(title: string, message: string) {
  const b = backend()
  // O erro vai para um canal público: a pasta do usuário (C:\Users\<nome>, /home/<nome>) vira "~".
  const text = `${title}: ${message}`.replace(/((?:[a-z]:)?[\\/](?:users|home)[\\/])[^\\/]+/gi, '$1~')
  await navigator.clipboard.writeText(`${text} (Oblyvium Launcher ${b.appVersion})`).catch(() => undefined)
  const link = await b.helpLink()
  if (link) b.openExternal(link)
  toast.success(t('Erro copiado'), { description: link ? t('Cole no canal de ajuda do Discord.') : t('Cole quando pedir ajuda para a staff.') })
}

export function isBusy(state: LaunchState) {
  return state === 'preparing' || state === 'running'
}

type RunView = Pick<State, 'launch' | 'games'>

/** Abrindo algo ou com algum jogo aberto. */
export function anyBusy(s: RunView) {
  return s.launch.state === 'preparing' || Object.keys(s.games).length > 0
}

/** O estado do Jogar de um alvo: cada modpack tem o seu com a opção de vários jogos. */
export function runOf(s: RunView, id: string | null): LaunchState {
  if (id == null) return 'idle'
  if (s.launch.state === 'preparing' && s.launch.serverId === id) return 'preparing'
  if (id in s.games) return 'running'
  if (s.launch.state === 'crashed' && s.launch.serverId === id) return 'crashed'
  return 'idle'
}

/** Trocar de alvo: livre com tudo fechado; com a opção de vários jogos, também com jogo aberto (não abrindo). */
export function canSwitch(s: RunView) {
  if (!anyBusy(s)) return true
  return s.launch.state !== 'preparing' && backend().launcherSettings().allowMultipleGames
}

/** O Jogar do alvo selecionado. */
export const useRun = () => useLauncher((s) => runOf(s, s.serverId))

export const useServer = () => useLauncher((s) => s.servers.find((x) => x.id === s.serverId) ?? null)
export const useProfile = () => useLauncher((s) => s.profiles.find((p) => p.id === s.profileId) ?? s.profiles[0] ?? null)
export const useAccount = () => useLauncher((s) => s.accounts.find((a) => a.id === s.accountId) ?? null)
