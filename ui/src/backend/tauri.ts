// Backend do launcher em Tauri. Fase 2b: janela, configurações, servidores, perfis, mods do modpack e contas vêm
// do Rust; a Fase 2c trouxe status, notícias, notificações e changelog. A Fase 4c trouxe o Jogar, o Verificar, o Parar
// e os avisos de memória e de Vulkan. A Fase 5a trouxe a aba de conteúdo, a Descobrir (Modrinth e CurseForge), o `.oblyvium`,
// as capturas e o log. A Fase 5b2 trouxe os modpacks dos jogadores (criar, `.mrpack`, editar, mundos e arquivos). A Fase 5c
// trouxe as skins e os relatórios de queda. A Fase 6a trouxe o atualizador. Nada mais vem da simulação (mock.ts).
import { Channel, convertFileSrc, invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { t } from '@/i18n'
import { PROFILE_ICONS } from './profile-icons'
import { render } from './richtext'
import { UserError } from './types'
import type { AccountInfo, AdditionCounts, AdditionsInfo, Article, Backend, ChangelogRelease, ContentFile, ContentType, CrashDraft, FeedItem, FileEntry, GameSettings, InstanceSettings, InstanceVersions, LaunchHandlers, LauncherSettings, LaunchProgress, LibrarySkin, LoaderId, MissingFile, OpenGame, PackMod, PackVersion, ProfileInfo, ProfileSettings, ProjectDetails, SearchHit, ServerInfo, SiteServer, SkinProfile, TaskHandlers, UpdateEvent } from './types'

/** Contas na ordem em que entraram e a selecionada (AccountsView do Rust). */
type AccountsView = { list: AccountInfo[]; selected: string | null }
type LoginReply = { account: AccountInfo; accounts: AccountsView }

/** Eventos do Jogar e do Verificar (PlayEvent do Rust). */
type PlayEvent =
  | { kind: 'status'; text: string }
  | { kind: 'progress'; phase: LaunchProgress['phase']; percent: number; files: number; done: number; total: number; speed: number }
  | { kind: 'askJava'; major: number }
  | { kind: 'modsDisabled'; files: string[] }
  | { kind: 'blocked'; items: { title: string; type: ContentType }[] }
  | { kind: 'log'; stream: 'stdout' | 'stderr'; line: string }
  | { kind: 'started' }
  | { kind: 'exit'; code: number | null; started: boolean; crashReport: string | null; stoppedByPlayer: boolean }

/** Canal que entrega os eventos aos handlers; a pergunta do Java volta pelo answer_java. */
function playChannel(h: Partial<LaunchHandlers>): Channel<PlayEvent> {
  const ch = new Channel<PlayEvent>()
  ch.onmessage = (e) => {
    switch (e.kind) {
      case 'status': h.onStatus?.(e.text); break
      case 'progress': h.onProgress?.({ phase: e.phase, percent: e.percent, files: e.files, done: e.done, total: e.total, speed: e.speed }); break
      case 'askJava':
        void Promise.resolve(h.askDownloadJava?.({ major: e.major }) ?? false)
          .catch(() => false)
          .then((accept) => invoke('answer_java', { accept }))
          .catch((err) => console.error('[tauri] answer_java', err))
        break
      case 'modsDisabled': h.onModsDisabled?.(e.files); break
      case 'blocked': h.onBlocked?.(e.items); break
      case 'log': h.onLog?.({ stream: e.stream, line: e.line }); break
      case 'started': h.onStarted?.(); break
      case 'exit': h.onExit?.({ code: e.code, started: e.started, crashReport: e.crashReport, stoppedByPlayer: e.stoppedByPlayer }); break
    }
  }
  return ch
}

type Snapshot = {
  appVersion: string
  firstLaunch: boolean
  launcherSettings: LauncherSettings
  gameSettings: GameSettings
  language: string | null
  maximized: boolean
  accounts: AccountsView
}

/** O que a tela lê da distribuição (DistroView do Rust); chaves de packMods e profileSettings por configKey. */
type DistroView = {
  servers: ServerInfo[]
  selectedServerId: string | null
  profiles: Record<string, { selected: string; list: ProfileInfo[] }>
  packMods: Record<string, PackMod[]>
  profileSettings: Record<string, ProfileSettings>
  gameSettings: GameSettings
  /** Os modpacks dos jogadores, inteiros, por id (Instance do Rust). */
  instances: Record<string, InstanceRaw>
  /** Tempo jogado nos servidores oficiais, em ms, por id. */
  playTime: Record<string, number>
}

/** Instance do Rust: o `instance.json` do modpack. */
type InstanceRaw = Omit<InstanceSettings, 'source' | 'lastPlayed' | 'created'> & {
  id: string
  name: string
  icon: string | null
  lastPlayed: unknown
  created: unknown
  source: { name?: string | null; version?: string | null; projectId?: string | null } | null
}

/** Andamento de importar e instalar um modpack (TaskEvent do Rust). */
type TaskEvent = { kind: 'status'; text: string } | { kind: 'progress'; percent: number }

function taskChannel(h: TaskHandlers, status: (text: string) => string): Channel<TaskEvent> {
  const ch = new Channel<TaskEvent>()
  ch.onmessage = (e) => {
    if (e.kind === 'status') h.onStatus(status(e.text))
    else h.onProgress(e.percent)
  }
  return ch
}

/** `mapInstanceSettings` do electron.ts. */
function instanceSettingsOf(i: InstanceRaw): InstanceSettings {
  return {
    mcVersion: i.mcVersion,
    loader: i.loader,
    loaderVersion: i.loaderVersion,
    ramMb: i.ramMb,
    jvmArgs: i.jvmArgs,
    javaPath: i.javaPath,
    width: i.width,
    height: i.height,
    fullscreen: i.fullscreen,
    playTimeMs: i.playTimeMs,
    lastPlayed: i.lastPlayed as string | null,
    created: i.created as string,
    source: i.source ? { name: i.source.name ?? null, version: i.source.version ?? null, projectId: i.source.projectId ?? null } : null,
    preset: i.preset ?? null,
  }
}

const DEFAULT_PROFILE = 'padrao'
const configKey = (serverId: string, profileId: string) => (profileId === DEFAULT_PROFILE ? serverId : `${serverId}@${profileId}`)
const nameError = (name: string) => {
  const n = name.trim().length
  return n >= 1 && n <= 32 ? null : 'Use de 1 a 32 caracteres.'
}

/** Como packmods::tree no Rust: um filho só está disponível se o pai está disponível e ligado. */
function setAvailability(mods: PackMod[], parentActive: boolean) {
  for (const m of mods) {
    m.available = parentActive
    setAvailability(m.children, parentActive && m.enabled)
  }
}

/** Erro do Rust com título (UserErr) vira UserError; texto solto ganha o título do contexto. */
function toUserError(e: unknown, title: string): UserError {
  if (e && typeof e === 'object' && 'title' in e && 'message' in e) {
    const vars = 'vars' in e ? (e.vars as Record<string, string>) : undefined
    return new UserError(String(e.title), String(e.message), vars, 'code' in e ? String(e.code) : undefined)
  }
  return new UserError(title, String(e))
}

/** ProjectView do Rust: o corpo vem cru e vira `bodyHtml` aqui. */
type ProjectRaw = Omit<ProjectDetails, 'bodyHtml'> & { body: string }

const rethrow = (title: string) => (e: unknown): never => {
  throw toUserError(e, title)
}

export async function createTauriBackend(): Promise<Backend> {
  // As leituras do contrato são síncronas: saem deste retrato, e cada alteração atualiza o retrato e manda o comando.
  const snap = await invoke<Snapshot>('boot_snapshot')
  const win = getCurrentWindow()
  const fail = (cmd: string) => (e: unknown) => console.error(`[tauri] ${cmd}`, e)
  let view: DistroView | null = null
  // Último estado que o Rust confirmou: é para ele que a visão volta quando um comando falha.
  let confirmed: DistroView | null = null
  const show = (v: DistroView) => {
    // O ícone de um modpack chega como caminho no disco.
    for (const s of v.servers) if (s.kind === 'instance' && s.icon) s.icon = convertFileSrc(s.icon)
    view = v
    confirmed = structuredClone(v)
    snap.gameSettings = v.gameSettings
  }
  // Uma fila só: o Rust recebe e responde as mudanças na ordem em que foram feitas.
  let queue: Promise<unknown> = Promise.resolve()
  const enqueue = <T,>(run: () => Promise<T>): Promise<T> => {
    const p = queue.catch(() => {}).then(run)
    queue = p
    return p
  }
  let seq = 0
  // Contas: mesma regra da visão — falha volta ao último estado confirmado pelo Rust, e só na mudança mais nova.
  let accSeq = 0
  let confirmedAccounts = snap.accounts
  const gotAccounts = (a: AccountsView) => {
    snap.accounts = a
    confirmedAccounts = a
  }
  /** Aplica a mudança na visão na hora e manda o comando; se falhar e for a última mudança, volta a visão. */
  const send = (cmd: string, args: Record<string, unknown>, change?: (v: DistroView) => void) => {
    const id = ++seq
    if (view && change) change(view)
    return enqueue(() => invoke<DistroView>(cmd, args)).then(show, (e) => {
      // A fila roda um comando por vez: sendo o último, todos os anteriores já terminaram e `confirmed` é o do Rust.
      if (id === seq) view = confirmed && structuredClone(confirmed)
      throw e
    })
  }
  const load = () => enqueue(() => invoke<DistroView>('load_distribution')).then(show)
  /** Comando de modpack que devolve a visão: na fila, e a tela passa a mostrar o que o Rust confirmou. */
  const change = (cmd: string, args: Record<string, unknown>, title: string) =>
    enqueue(() => invoke<DistroView>(cmd, args)).then(show, rethrow(title))
  /** Como `change`, para os que devolvem `[id, visão]`. */
  const create = (cmd: string, args: Record<string, unknown>, title: string) =>
    enqueue(() => invoke<[string, DistroView]>(cmd, args)).then(([id, v]) => {
      show(v)
      return id
    }, rethrow(title))

  return {
    kind: 'tauri',
    appVersion: snap.appVersion,
    isDev: import.meta.env.DEV,

    async boot() {
      try {
        await load()
      } catch (e) {
        return { ok: false, message: String(e) }
      }
      if (snap.maximized) await win.maximize()
      return { ok: true, firstLaunch: snap.firstLaunch }
    },
    async refreshDistribution() {
      await load()
    },

    servers: () => view?.servers ?? [],
    selectedServerId: () => view?.selectedServerId ?? null,
    selectServer(id) {
      return send('select_server', { id }, (v) => { v.selectedServerId = id }).then(() => undefined, rethrow('Não foi possível trocar de modpack'))
    },
    profiles: (serverId) => view?.profiles[serverId]?.list ?? [],
    selectedProfileId: (serverId) => view?.profiles[serverId]?.selected ?? DEFAULT_PROFILE,
    selectProfile(serverId, profileId) {
      return send('select_profile', { serverId, profileId }, (v) => {
        const entry = v.profiles[serverId]
        if (entry) entry.selected = profileId
      }).then(() => undefined, rethrow('Não foi possível trocar de perfil'))
    },
    updateProfile(serverId, profileId, o) {
      const changes: Partial<ProfileInfo> = {}
      if (o.name !== undefined && nameError(o.name) == null) changes.name = o.name.trim()
      if (o.icon !== undefined && PROFILE_ICONS.some((i) => i.name === o.icon)) changes.icon = o.icon
      send('update_profile', { serverId, profileId, name: o.name ?? null, icon: o.icon ?? null }, (v) => {
        const entry = v.profiles[serverId]
        // Lista e perfil novos: quem compara por referência vê a mudança.
        if (entry) entry.list = entry.list.map((x) => (x.id === profileId ? { ...x, ...changes } : x))
      }).catch(fail('update_profile'))
    },
    async removeProfile(serverId, profileId) {
      try {
        await send('remove_profile', { serverId, profileId })
      } catch (e) {
        throw new UserError('Não foi possível excluir o perfil', String(e))
      }
    },
    profileIcons: () => PROFILE_ICONS,
    validateProfileName: nameError,
    packMods: (serverId, profileId) => view?.packMods[configKey(serverId, profileId)] ?? [],
    setPackModEnabled(serverId, profileId, path, enabled) {
      send('set_pack_mod_enabled', { serverId, profileId, path, enabled }, (v) => {
        let list: PackMod[] | undefined = v.packMods[configKey(serverId, profileId)]
        for (const id of path.slice(0, -1)) list = list?.find((m) => m.id === id)?.children
        const mod = list?.find((m) => m.id === path[path.length - 1])
        if (!mod) return
        mod.enabled = enabled
        setAvailability(mod.children, mod.available && enabled)
      }).catch(fail('set_pack_mod_enabled'))
    },
    profileSettings: (serverId, profileId) =>
      view?.profileSettings[configKey(serverId, profileId)] ?? { javaPath: null, javaSupported: '' },

    accounts: () => snap.accounts.list,
    selectedAccountId: () => snap.accounts.selected,
    selectAccount(id) {
      const mine = ++accSeq
      if (snap.accounts.list.some((a) => a.id === id)) snap.accounts = { ...snap.accounts, selected: id }
      enqueue(() => invoke<AccountsView>('select_account', { id })).then(
        (a) => {
          confirmedAccounts = a
          if (mine === accSeq) snap.accounts = a
        },
        (e) => {
          // Como send(): volta ao que o Rust confirmou, e só se nada mais novo mexeu nas contas.
          if (mine === accSeq) snap.accounts = confirmedAccounts
          fail('select_account')(e)
        },
      )
    },
    async validateSelectedAccount() {
      // Na fila: valida a conta que acabou de ser escolhida, não a anterior.
      try {
        return await enqueue(() => invoke<boolean>('validate_selected_account'))
      } catch {
        return true
      }
    },
    async loginMicrosoft() {
      // Fora da fila: a janela da Microsoft pode ficar aberta por minutos.
      try {
        // Fora da fila, mas depois dela: uma troca de conta pendente chega ao Rust antes, e a resposta é a mais nova.
        await queue.catch(() => {})
        const r = await invoke<LoginReply | null>('login_microsoft')
        if (!r) return null
        ++accSeq
        gotAccounts(r.accounts)
        return r.account
      } catch (e) {
        throw toUserError(e, 'Não foi possível entrar com a Microsoft')
      }
    },
    async loginOffline(name) {
      try {
        const r = await enqueue(() => invoke<LoginReply>('login_offline', { name }))
        ++accSeq
        gotAccounts(r.accounts)
        return r.account
      } catch (e) {
        throw toUserError(e, 'Não foi possível criar a conta')
      }
    },
    async logout(id) {
      try {
        await queue.catch(() => {})
        const a = await invoke<AccountsView | null>('logout', { id })
        if (!a) return false
        ++accSeq
        gotAccounts(a)
        return true
      } catch (e) {
        throw toUserError(e, 'Não foi possível sair da conta')
      }
    },

    async serverStatus(serverId) {
      try {
        return await invoke<{ online: number; max: number; pingMs: number } | null>('server_status', { serverId })
      } catch (e) {
        fail('server_status')(e)
        return null
      }
    },
    async siteStatus() {
      try {
        return await invoke<SiteServer[]>('site_status')
      } catch (e) {
        fail('site_status')(e)
        return []
      }
    },
    async news() {
      try {
        return await invoke<Article[] | null>('load_news')
      } catch (e) {
        fail('load_news')(e)
        return null
      }
    },
    async pollFeed() {
      try {
        return await invoke<FeedItem[]>('poll_feed')
      } catch (e) {
        fail('poll_feed')(e)
        return []
      }
    },
    markFeedSeen(ids) {
      // Fora da fila: o Rust grava sem corrida, e esperar atrás de um comando lento deixaria o poll trazer de volta o que já foi limpo.
      invoke('mark_feed_seen', { ids }).catch(fail('mark_feed_seen'))
    },
    async changelog() {
      try {
        return await invoke<ChangelogRelease | null>('load_changelog')
      } catch (e) {
        fail('load_changelog')(e)
        return null
      }
    },
    // O convite é da 5.x: quem está aqui já usa o 6.0.
    betaInvite: async () => null,
    async installBeta() {},
    async helpLink() {
      return invoke<string | null>('help_link').catch(() => null)
    },
    openExternal(url) {
      invoke('open_external', { url }).catch(fail('open_external'))
    },
    shareLog: (text) => invoke<string>('share_log', { text }).catch(rethrow('Não foi possível compartilhar o log')),
    async launch(h) {
      try {
        return await invoke<boolean>('play', { events: playChannel(h) })
      } catch (e) {
        throw toUserError(e, 'Não foi possível abrir o jogo')
      }
    },
    stop(target) {
      invoke('stop_game', { target: target ?? null }).catch(fail('stop_game'))
    },
    openGames() {
      return invoke<string[]>('open_games')
    },
    preparingTarget() {
      return invoke<string | null>('preparing_target')
    },
    reattachGame(target, h) {
      return invoke<OpenGame | null>('reattach_game', { target, events: playChannel(h) })
    },
    async verifyFiles(h) {
      try {
        return await invoke<boolean>('verify_files', { events: playChannel(h) })
      } catch (e) {
        throw toUserError(e, 'Erro Durante a Verificação de Arquivos')
      }
    },
    async prefetchServer(serverId, onProgress) {
      try {
        return await invoke<boolean>('prefetch_now', { serverId, events: playChannel({ onProgress }) })
      } catch (e) {
        throw toUserError(e, 'Erro Durante o Download de Arquivos')
      }
    },
    missingDownload(serverId) {
      return invoke<number>('missing_download', { serverId })
    },
    async memoryWarning(serverId, profileId) {
      try {
        return await invoke<{ freeMb: number; needMb: number } | null>('memory_warning', { serverId, profileId })
      } catch (e) {
        fail('memory_warning')(e)
        return null
      }
    },
    async vulkanProblem(serverId) {
      try {
        return (await invoke<boolean>('vulkan_problem', { serverId })) ? true : null
      } catch (e) {
        fail('vulkan_problem')(e)
        return null
      }
    },
    listContent: (serverId, profileId, type) =>
      invoke<ContentFile[]>('list_content', { serverId, profileId, kind: type }).catch(rethrow('Não foi possível carregar o conteúdo')),
    setContentEnabled: (serverId, profileId, type, fileName, enabled) =>
      invoke<void>('set_content_enabled', { serverId, profileId, kind: type, fileName, enabled }).catch(rethrow('Não foi possível alterar o item')),
    removeContent: (serverId, profileId, type, fileName) =>
      invoke<void>('remove_content', { serverId, profileId, kind: type, fileName }).catch(rethrow('Não foi possível remover o item')),
    // O versionId é ignorado, como na 5.x: o Rust usa a versão achada no último listContent.
    updateContent: (serverId, profileId, type, fileName) =>
      invoke<void>('update_content', { serverId, profileId, kind: type, fileName }).catch(rethrow('Não foi possível atualizar')),
    openContentFolder(serverId, profileId, type) {
      invoke('open_content_folder', { serverId, profileId, kind: type }).catch(fail('open_content_folder'))
    },
    async screenshots(serverId, profileId) {
      const list = await invoke<{ name: string; path: string }[]>('screenshots', { serverId, profileId }).catch(() => [])
      return list.map((s) => ({ name: s.name, url: convertFileSrc(s.path) }))
    },
    latestLog: (serverId, profileId) => invoke<string | null>('latest_log', { serverId, profileId }).catch(() => null),
    openGameFolder(serverId, profileId, sub) {
      invoke('open_game_folder', { serverId, profileId, sub: sub ?? null }).catch(fail('open_game_folder'))
    },
    uploadContent: (serverId, profileId, type) =>
      invoke<number>('upload_content', { serverId, profileId, kind: type, title: t('Escolha os arquivos') }).catch(rethrow('Não foi possível adicionar os arquivos')),
    addContentFiles: (serverId, profileId, type, files) =>
      invoke<number>('add_content_files', { serverId, profileId, kind: type, files }).catch(rethrow('Não foi possível adicionar os arquivos')),
    showFile(path) {
      invoke('show_file', { path }).catch(fail('show_file'))
    },

    categories: (type, source) => invoke<string[]>('content_categories', { kind: type, source }).catch(() => []),
    search: async (o) => {
      // Depois da fila: uma troca de servidor pendente chega ao Rust antes.
      await queue.catch(() => {})
      return invoke<{ hits: SearchHit[]; total: number; pageSize: number }>('content_search', { o }).catch(rethrow('Busca indisponível'))
    },
    async project(idOrSlug) {
      await queue.catch(() => {})
      const { body, ...rest } = await invoke<ProjectRaw>('content_project', { idOrSlug }).catch(rethrow('Projeto indisponível'))
      return { ...rest, bodyHtml: render(body) }
    },
    install: async (projectId) => {
      await queue.catch(() => {})
      return invoke<void>('content_install', { projectId }).catch(rethrow('Não foi possível instalar'))
    },

    exportAdditions: (serverId, profileId, include) =>
      invoke<{ file: string; counts: AdditionCounts } | null>('export_additions', { serverId, profileId, include, title: t('Compartilhar adições') }).catch(
        rethrow('Não foi possível exportar as adições'),
      ),
    pickAdditions: () => invoke<string | null>('pick_additions', { title: t('Escolha um pacote de adições (.oblyvium)') }),
    describeAdditions: (file) => invoke<AdditionsInfo>('describe_additions', { file }).catch(rethrow('Pacote inválido')),
    importAdditions(file, h) {
      const events = new Channel<number>()
      events.onmessage = (percent) => h.onProgress(percent)
      return invoke<string>('import_additions', { file, events }).catch(rethrow('Não foi possível importar as adições'))
    },

    reloadInstances: () => change('reload_instances', {}, 'Não foi possível carregar os modpacks'),
    gameVersions: () => invoke<{ id: string; type: string }[]>('game_versions').catch(rethrow('Versões indisponíveis')),
    supportedVersions: (loader: LoaderId) => invoke<string[] | null>('supported_versions', { loader }).catch(rethrow('Versões indisponíveis')),
    loaderVersions: (loader: LoaderId, mcVersion) => invoke<{ id: string; stable: boolean }[]>('loader_versions', { loader, mcVersion }).catch(rethrow('Versões indisponíveis')),
    createInstance: (o) => create('create_instance', o, 'Não foi possível criar o modpack'),
    async pickImage() {
      const r = await invoke<{ path: string } | null>('pick_image', { title: t('Escolha uma imagem para o modpack') }).catch(rethrow('Imagem grande demais'))
      return r && { path: r.path, url: convertFileSrc(r.path) }
    },
    // Importar e instalar ficam fora da fila (podem levar minutos e travariam os cliques na tela); a lista vem de novo
    // pela fila no fim, para não passar por cima de uma mudança feita no meio.
    async importMrpack(h, file) {
      const events = taskChannel(h, (s) => t(s))
      const r = await invoke<[string, DistroView] | null>('import_mrpack', { file: file ?? null, title: t('Escolha um modpack (.mrpack)'), events }).catch(
        rethrow('Não foi possível importar o modpack'),
      )
      if (!r) return null
      await change('reload_instances', {}, 'Não foi possível carregar os modpacks')
      return r[0]
    },
    async installModpack(projectId, h, versionId) {
      // "Baixando <nome do modpack>" já vem pronto; os outros textos são traduzidos, como na 5.x.
      const events = taskChannel(h, (s) => (s.startsWith('Baixando ') && !s.startsWith('Baixando os') ? s : t(s)))
      const [id] = await invoke<[string, DistroView]>('install_modpack', { projectId, versionId: versionId ?? null, events }).catch(rethrow('Não foi possível instalar o modpack'))
      await change('reload_instances', {}, 'Não foi possível carregar os modpacks')
      return id
    },
    modpackVersions: (projectId) => invoke<PackVersion[]>('modpack_versions', { projectId }).catch(() => []),
    instanceVersions: (id) => invoke<InstanceVersions>('instance_versions', { id }).catch(() => ({ versions: [], installed: '', update: null, backup: null, switching: false })),
    async switchModpack(id, versionId, h) {
      const events = taskChannel(h, (s) => t(s))
      const [missing] = await invoke<[MissingFile[], DistroView]>('switch_modpack', { id, versionId, events }).catch(rethrow('Não foi possível trocar a versão'))
      await change('reload_instances', {}, 'Não foi possível carregar os modpacks')
      return missing
    },
    revertModpack: async (id) => {
      await change('revert_modpack', { id }, 'Não foi possível voltar a versão')
    },
    modpackMissing: (id) => invoke<MissingFile[]>('modpack_missing', { id }).catch(() => []),
    takeDownloads: (id) => invoke<MissingFile[]>('take_downloads', { id }).catch(rethrow('Não foi possível conferir os downloads')),
    async pendingModpacks() {
      const list = await invoke<[string, string][]>('pending_modpacks').catch(() => [])
      return list.map(([id, title]) => ({ id, title }))
    },
    async cancelModpack(id) {
      await invoke('cancel_modpack', { id }).catch(rethrow('Não foi possível cancelar'))
      // Cancelar uma troca restaura versão/loader/origem antigos: a lista da tela precisa vir de novo.
      await change('reload_instances', {}, 'Não foi possível carregar os modpacks')
    },
    exportMrpack: (id, versionId) =>
      invoke<string | null>('export_mrpack', { id, versionId, title: t('Exportar modpack') }).catch(rethrow('Não foi possível exportar o modpack')),
    playTimeMs: (id) => view?.instances[id]?.playTimeMs ?? view?.playTime[id] ?? 0,
    instanceSettings(id) {
      const i = view?.instances[id]
      if (!i) throw new UserError('Modpack não encontrado', 'Este modpack foi apagado.')
      return instanceSettingsOf(i)
    },
    updateInstance: (id, patch) => change('update_instance', { id, patch }, 'Não foi possível salvar'),
    setInstanceIcon: (id, file) => change('set_instance_icon', { id, file }, 'Não foi possível trocar a imagem'),
    clearInstanceIcon: (id) => change('clear_instance_icon', { id }, 'Não foi possível trocar a imagem'),
    duplicateInstance: (id) => create('duplicate_instance', { id }, 'Não foi possível duplicar'),
    removeInstance: (id) => change('remove_instance', { id }, 'Não foi possível excluir o modpack'),
    async worlds(id) {
      const list = await invoke<{ folder: string; lastPlayed: number; icon: string | null }[]>('worlds', { id }).catch(() => [])
      return list.map((w) => ({ folder: w.folder, lastPlayed: w.lastPlayed, iconUrl: w.icon ? `${convertFileSrc(w.icon)}?v=${w.lastPlayed}` : null }))
    },
    removeWorld: (id, folder) => invoke<void>('remove_world', { id, folder }).catch(rethrow('Não foi possível excluir o mundo')),
    listFiles: (id, rel) => invoke<FileEntry[]>('list_files', { id, rel }).catch(() => []),
    openInstancePath(id, rel) {
      invoke('open_instance_path', { id, rel }).catch(fail('open_instance_path'))
    },
    pathForFile: () => '',
    watchFileDrops(h) {
      const stop = getCurrentWebview().onDragDropEvent((e) => {
        const p = e.payload
        if (p.type === 'drop') {
          h.over(false)
          h.drop(p.paths, { x: p.position.x / window.devicePixelRatio, y: p.position.y / window.devicePixelRatio })
        } else {
          h.over(p.type !== 'leave')
        }
      })
      return () => void stop.then((f) => f())
    },

    // Os que preparam um relatório rejeitam sem texto quando não há o que mostrar; a store ignora a rejeição.
    prepareCrashReport: () => invoke<CrashDraft | null>('prepare_crash_report'),
    prepareLaunchFailureReport: () => invoke<CrashDraft | null>('prepare_launch_failure_report'),
    pendingCrashReport: () => invoke<CrashDraft | null>('pending_crash_report'),
    dismissCrashReport: () => invoke<void>('dismiss_crash_report'),

    onUpdate(cb) {
      // O Rust não busca sozinho: a primeira busca e a repetição de 30 min saem daqui, com o ouvinte já registrado.
      void listen<UpdateEvent>('update', (e) => cb(e.payload)).then(() => {
        invoke('check_update').catch(fail('check_update'))
        setInterval(() => invoke('check_update').catch(fail('check_update')), 30 * 60 * 1000)
      })
    },
    checkForUpdate() {
      invoke('check_update').catch(fail('check_update'))
    },
    checkForUpdateNow: () => invoke<'none' | 'update' | 'error'>('check_update_now').catch(() => 'error' as const),
    downloadUpdate() {
      invoke('download_update').catch(fail('download_update'))
    },
    installUpdate: () => invoke<void>('install_update').catch(rethrow('Jogo aberto')),
    sendCrashReport: (draft, description) =>
      invoke<void>('send_crash_report', { draft, description }).catch(rethrow('Relatório não enviado')),
    prepareLogReport: (serverId, profileId) =>
      invoke<CrashDraft>('prepare_log_report', { serverId, profileId }).catch(rethrow('Relatório não enviado')),

    skinProfile: () => invoke<SkinProfile>('skin_profile').catch(rethrow('Não foi possível carregar as skins')),
    uploadSkin: (dataUrl, variant) => invoke<SkinProfile>('upload_skin', { dataUrl, variant }).catch(rethrow('Não foi possível trocar a skin')),
    resetSkin: () => invoke<SkinProfile>('reset_skin').catch(rethrow('Não foi possível restaurar a skin')),
    setCape: (capeId) => invoke<SkinProfile>('set_cape', { capeId }).catch(rethrow('Não foi possível trocar a capa')),
    skinLibrary: () => invoke<LibrarySkin[]>('skin_library').catch(rethrow('Não foi possível carregar a biblioteca')),
    addSkinFromFile: () =>
      invoke<LibrarySkin | null>('add_skin_from_file', { title: t('Escolha uma skin (.png 64×64)') }).catch(rethrow('Não foi possível adicionar a skin')),
    addSkinFromCurrent: (name) => invoke<LibrarySkin | null>('add_skin_from_current', { name }).catch(rethrow('Não foi possível salvar a skin')),
    renameLibrarySkin: (id, name) => invoke<void>('rename_library_skin', { id, name }).catch(rethrow('Não foi possível renomear a skin')),
    removeLibrarySkin: (id) => invoke<void>('remove_library_skin', { id }).catch(rethrow('Não foi possível remover a skin')),
    applyLibrarySkin: (id, variant) => invoke<SkinProfile>('apply_library_skin', { id, variant }).catch(rethrow('Não foi possível trocar a skin')),

    launcherSettings: () => ({ ...snap.launcherSettings }),
    setLauncherSetting(key, value) {
      const was = snap.launcherSettings[key]
      snap.launcherSettings = { ...snap.launcherSettings, [key]: value }
      enqueue(() => invoke<LauncherSettings>('set_launcher_setting', { key, value }))
        .then((s) => { snap.launcherSettings = s })
        .catch((e) => {
          // Só a própria chave volta: outra troca ainda em voo não perde o valor mostrado.
          snap.launcherSettings = { ...snap.launcherSettings, [key]: was }
          fail('set_launcher_setting')(e)
        })
    },
    gameSettings: () => ({ ...snap.gameSettings }),
    setGameSetting(key, value) {
      const was = snap.gameSettings[key]
      snap.gameSettings = { ...snap.gameSettings, [key]: value }
      enqueue(() => invoke<GameSettings>('set_game_setting', { key, value }))
        .then((s) => { snap.gameSettings = s })
        .catch((e) => {
          // Só a própria chave volta: outra troca ainda em voo não perde o valor mostrado.
          snap.gameSettings = { ...snap.gameSettings, [key]: was }
          fail('set_game_setting')(e)
        })
    },
    async setPerformancePreset(id) {
      const s = await enqueue(() => invoke<GameSettings>('set_game_setting', { key: 'performancePreset', value: id }))
      snap.gameSettings = s
      return { ...s }
    },
    language: () => snap.language,
    setLanguage(lang) {
      snap.language = lang
      invoke('set_language', { lang }).catch(fail('set_language'))
    },
    openDataFolder() {
      invoke('open_data_folder').catch(fail('open_data_folder'))
    },

    toggleMaximize() {
      void win.toggleMaximize()
    },
    onWindowMaximized(cb) {
      let last: boolean | null = null
      const emit = async () => {
        const maximized = await win.isMaximized()
        if (maximized === last) return
        // A primeira leitura só informa; as seguintes também guardam para a próxima abertura.
        if (last !== null) invoke('set_maximized', { maximized }).catch(fail('set_maximized'))
        last = maximized
        cb(maximized)
      }
      void emit()
      void win.onResized(() => void emit())
    },
    windowMinimize() {
      void win.minimize()
    },
    windowClose() {
      void win.close()
    },
  }
}
