import { t } from '@/i18n'

// Contrato entre a interface e o launcher. A implementação Electron chama os
// módulos de app/assets/js; a simulada (mock.ts) serve para desenvolver no navegador.

export type SceneKey = 'arcane' | 'ember' | 'tide' | 'grove' | 'dusk' | 'frost'

export type ServerInfo = {
  id: string
  name: string
  description: string
  mcVersion: string
  version: string
  loader: string
  icon: string | null
  background: string | null
  address: string | null
  main: boolean
  scene: SceneKey
  packModCount: number
  /** Grupo do servidor (Vulkan ou OpenGL), como no launcher antigo. */
  group: 'Vulkan' | 'OpenGL'
  kind: 'official' | 'instance'
}

export type LoaderId = 'vanilla' | 'fabric' | 'forge' | 'neoforge'

export type InstanceSettings = {
  mcVersion: string
  loader: LoaderId
  loaderVersion: string | null
  ramMb: number | null
  jvmArgs: string
  javaPath: string | null
  width: number | null
  height: number | null
  fullscreen: boolean
  playTimeMs: number
  lastPlayed: string | null
  created: string
  source: { name: string | null; version: string | null; projectId: string | null } | null
  /** Predefinição de desempenho; sem ela (ou `null`), Personalizado. */
  preset?: PerformancePreset | null
}

export type InstancePatch = Partial<Pick<InstanceSettings, 'mcVersion' | 'loader' | 'loaderVersion' | 'ramMb' | 'jvmArgs' | 'javaPath' | 'width' | 'height' | 'fullscreen' | 'preset'>> & { name?: string }

export type WorldInfo = { folder: string; lastPlayed: number; iconUrl: string | null }

export type FileEntry = { name: string; dir: boolean; size: number; modified: number }

export type AdditionCounts = { mods: number; resourcepacks: number; shaders: number; configs: number; options: number }

export type AdditionsInclude = { mods: boolean; resourcepacks: boolean; shaders: boolean; configs: boolean; options: boolean }

export type AdditionsInfo = { serverId: string; serverName: string; available: boolean; minecraft: string | null; mcMismatch: boolean; counts: AdditionCounts }

export type TaskHandlers = { onStatus: (text: string) => void; onProgress: (percent: number) => void }

export type ProfileInfo = { id: string; name: string; icon: string; created: string | null; isDefault: boolean }

export type AccountInfo = { id: string; name: string; kind: 'microsoft' | 'offline' | 'mojang' }

export type ContentType = 'mod' | 'resourcepack' | 'shader'

export type MissingFile = { project: string; fileName: string; pageUrl: string; folder: string; fingerprint: number; hash: string }

export type PackVersion = { id: string; name: string; mcVersion: string; loader: string; date: string; release: boolean }
export type InstanceVersions = { versions: PackVersion[]; installed: string; update: PackVersion | null; backup: string | null; switching: boolean }

export type DiscoverType = ContentType | 'modpack'

export type ContentFile = {
  fileName: string
  type: ContentType
  enabled: boolean
  title: string
  projectId: string | null
  iconUrl: string | null
  version: string | null
  update: { id: string; number: string } | null
}

export type PackMod = {
  id: string
  path: string[]
  name: string
  version: string
  required: boolean
  enabled: boolean
  available: boolean
  children: PackMod[]
}

/** Java é por servidor e perfil: cada versão do Minecraft pede o seu. */
export type ProfileSettings = {
  javaPath: string | null
  javaSupported: string
}

/** Memória e janela do jogo valem para todos os servidores e perfis. */
export type GameSettings = {
  maxRamGB: number
  ramMinGB: number
  ramMaxGB: number
  ramRecommendedGB: number
  systemRamGB: number
  width: number
  height: number
  fullscreen: boolean
  performancePreset: PerformancePreset
  suggestedPreset: PerformancePreset
}

export type PerformancePreset = 'light' | 'balanced' | 'high' | 'custom'

export type LauncherSettings = {
  discordPresence: boolean
  allowPrerelease: boolean
  autoConnect: boolean
  /** O que o launcher faz quando o jogo abre. */
  launcherOnPlay: 'tray' | 'minimize' | 'keep'
  dataDirectory: string
  /** Baixa a atualização dos servidores oficiais com o launcher parado. */
  backgroundUpdates: boolean
  /** "Não perguntar de novo" no aviso antes de mandar o log ao mclo.gs. */
  shareLogWarned: boolean
  /** Jogos de modpacks diferentes abertos juntos (um oficial por vez). */
  allowMultipleGames: boolean
}

export type SiteServer = {
  name: string
  state: 'online' | 'starting' | 'restarting' | 'maintenance' | 'offline'
  unstable: boolean
  message: string | null
  expectedBackAt: number | null
}

export type Article = { title: string; link: string | null; date: string | null; author: string; summary: string }

export type ContentSource = 'modrinth' | 'curseforge'

export type SearchHit = {
  id: string
  slug: string
  title: string
  author: string
  description: string
  iconUrl: string | null
  downloads: number
  follows: number
  updated: string | null
  categories: string[]
  installed: boolean
}

export type ProjectDetails = {
  id: string
  slug: string
  title: string
  description: string
  bodyHtml: string
  iconUrl: string | null
  downloads: number
  follows: number
  updated: string | null
  categories: string[]
  gallery: { url: string; title: string | null }[]
  license: string | null
  sourceUrl: string | null
  source: ContentSource
  pageUrl: string
  type: DiscoverType
  installed: boolean
  compatibleVersion: { id: string; number: string; date: string | null } | null
}

export type LogLine = { t: string; level: 'INFO' | 'WARN' | 'ERROR' | 'DEBUG'; msg: string }

export type CrashDraft = {
  serverId: string
  code: number
  manual?: boolean
  logHash?: string
  files: { name: string; content: string }[]
  system: { os: string; java: string; totalRamMb: number; maxRamMb: number; mods: string[]; gpus: { name: string; vendor: string; driver: string }[] }
  /** Quedas da conexão na partida ("[hh:mm:ss] motivo"); presente só quando o jogo não fechou com erro. */
  drops?: string[]
  /** O servidor expulsou ("[hh:mm:ss] motivo"): a tela só mostra o motivo, sem arquivos nem envio. */
  kick?: string
  /** O que fazer com essa expulsão, pelo `kickHelp` da distribuição. */
  kickHelp?: { text: string; label?: string; url?: string }
  /** Causa provável da queda, lida no log: a tela diz o que fazer. Modpack do jogador vem só com ela, sem arquivos. */
  cause?: 'memory' | 'java' | 'missingMod' | 'driver'
  update?: { from: string; to: string }
  failure?: { title: string; message: string }
}

/** `files`: arquivos baixados numa leva, só no aviso final dela (o Reparar soma). */
/** `done`/`total` em bytes da leva e `speed` em bytes por segundo, quando o backend mede. */
export type LaunchProgress = { phase: 'verify' | 'download' | 'java'; percent: number; files?: number; done?: number; total?: number; speed?: number }

export type LaunchHandlers = {
  onStatus: (text: string) => void
  onProgress: (p: LaunchProgress) => void
  onBlocked: (items: { title: string; type: ContentType }[]) => void
  onModsDisabled: (fileNames: string[]) => void
  onLog: (line: { stream: 'stdout' | 'stderr'; line: string }) => void
  onStarted: () => void
  onExit: (r: { code: number | null; started: boolean; crashReport: string | null; stoppedByPlayer?: boolean }) => void
  askDownloadJava: (o: { major: number }) => Promise<boolean>
}

/** Um jogo aberto, como o launcher o devolve depois de um reload da janela. */
export type OpenGame = { target: string; profileId: string | null; startedAtMs: number; started: boolean; lines: { stream: 'stdout' | 'stderr'; line: string }[] }

export type SkinProfile = {
  skin: { url: string; variant: 'classic' | 'slim' } | null
  capes: { id: string; alias: string; url: string; active: boolean }[]
}

export type LibrarySkin = { id: string; name: string; variant: 'classic' | 'slim'; dataUrl: string }

export type FeedItem = {
  id: string
  type: string
  title: string
  body: string
  link: { url: string; label: string } | null
  highlight: boolean
  image: string | null
  sticky: boolean
  startsAtMs: number
}

export type UpdateEvent =
  | { kind: 'checking' }
  | { kind: 'available'; version: string }
  | { kind: 'progress'; percent: number }
  | { kind: 'ready'; version: string }
  | { kind: 'none' }
  | { kind: 'error'; message: string }

export type ChangelogRelease = { version: string; title: string; blocks: ({ type: 'p'; text: string } | { type: 'ul'; items: string[] })[]; publishedAt: string }

/** Erro para mostrar ao jogador. Título e mensagem são escritos em português e traduzidos aqui. */
export class UserError extends Error {
  title: string
  /** Qual erro foi, quando o backend diz (o login da Microsoft: `noProfile`, `under18`...). */
  code?: string
  constructor(title: string, message: string, vars?: Record<string, string | number>, code?: string) {
    super(t(message, vars))
    this.title = t(title, vars)
    this.code = code
  }
}

export type BootResult =
  | { ok: true; firstLaunch: boolean }
  | { ok: false; message: string }

export interface Backend {
  kind: 'electron' | 'mock' | 'tauri'
  appVersion: string
  isDev: boolean

  boot(): Promise<BootResult>
  refreshDistribution(): Promise<void>

  // Servidores e perfis
  servers(): ServerInfo[]
  selectedServerId(): string | null
  /** A promessa termina quando a troca chegou ao Rust (o Jogar e o Verificar esperam por ela). */
  selectServer(id: string): void | Promise<void>
  profiles(serverId: string): ProfileInfo[]
  selectedProfileId(serverId: string): string
  selectProfile(serverId: string, profileId: string): void | Promise<void>
  updateProfile(serverId: string, profileId: string, o: { name?: string; icon?: string }): void
  removeProfile(serverId: string, profileId: string): Promise<void>
  profileIcons(): { name: string; label: string; svg: string }[]
  validateProfileName(name: string): string | null

  // Contas
  accounts(): AccountInfo[]
  selectedAccountId(): string | null
  selectAccount(id: string): void
  validateSelectedAccount(): Promise<boolean>
  loginMicrosoft(): Promise<AccountInfo | null>
  loginOffline(name: string): Promise<AccountInfo>
  logout(id: string): Promise<boolean>

  // Jogo
  launch(h: LaunchHandlers): Promise<boolean>
  /** Para a abertura e o jogo do alvo (servidor ou modpack); sem alvo, a abertura em andamento. */
  stop(target?: string): void
  /** Os alvos dos jogos abertos (para a tela recarregada). */
  openGames(): Promise<string[]>
  /** O alvo da abertura em andamento que começou antes do reload; `null` se não há. */
  preparingTarget(): Promise<string | null>
  /** Passa os eventos do jogo aberto para estes handlers e devolve o que a tela perdeu; `null` se já fechou. */
  reattachGame(target: string, h: Pick<LaunchHandlers, 'onLog' | 'onStarted' | 'onExit'>): Promise<OpenGame | null>
  prepareCrashReport(): Promise<CrashDraft | null>
  prepareLaunchFailureReport(): Promise<CrashDraft | null>
  pendingCrashReport(): Promise<CrashDraft | null>
  dismissCrashReport(): Promise<void>
  memoryWarning(serverId: string, profileId: string): Promise<{ freeMb: number; needMb: number } | null>
  vulkanProblem(serverId: string): Promise<true | null>
  sendCrashReport(draft: CrashDraft, description: string): Promise<void>
  prepareLogReport(serverId: string, profileId: string): Promise<CrashDraft>
  pathForFile(file: File): string
  /** Só no Tauri: o drop do HTML não traz o caminho, então a janela avisa. Devolve como parar de ouvir. */
  watchFileDrops?(h: { over: (on: boolean) => void; drop: (paths: string[], at: { x: number; y: number }) => void }): () => void
  verifyFiles(h: Pick<LaunchHandlers, 'onStatus' | 'onProgress' | 'onModsDisabled'>): Promise<boolean>
  /** Baixa o servidor antes do primeiro Jogar; `false` se não rodou (opção desligada, outra tarefa) ou o Jogar assumiu. */
  prefetchServer(serverId: string, onProgress: LaunchHandlers['onProgress']): Promise<boolean>
  /** Bytes da Mojang e da pasta comum que ainda faltam no disco (sem os mods do perfil). */
  missingDownload(serverId: string): Promise<number>

  // Conteúdo do perfil
  listContent(serverId: string, profileId: string, type: ContentType): Promise<ContentFile[]>
  setContentEnabled(serverId: string, profileId: string, type: ContentType, fileName: string, enabled: boolean): Promise<void>
  removeContent(serverId: string, profileId: string, type: ContentType, fileName: string): Promise<void>
  updateContent(serverId: string, profileId: string, type: ContentType, fileName: string, versionId: string): Promise<void>
  openContentFolder(serverId: string, profileId: string, type: ContentType): void
  packMods(serverId: string, profileId: string): PackMod[]
  setPackModEnabled(serverId: string, profileId: string, path: string[], enabled: boolean): void
  screenshots(serverId: string, profileId: string): Promise<{ name: string; url: string }[]>
  latestLog(serverId: string, profileId: string): Promise<string | null>
  openGameFolder(serverId: string, profileId: string, sub?: string): void

  // Modrinth e CurseForge
  categories(type: DiscoverType, source: ContentSource): Promise<string[]>
  search(o: { query: string; type: DiscoverType; source: ContentSource; categories: string[]; sort: string; offset: number }): Promise<{ hits: SearchHit[]; total: number; pageSize: number }>
  project(idOrSlug: string): Promise<ProjectDetails>
  install(projectId: string): Promise<void>

  exportAdditions(serverId: string, profileId: string, include: AdditionsInclude): Promise<{ file: string; counts: AdditionCounts } | null>
  pickAdditions(): Promise<string | null>
  describeAdditions(file: string): Promise<AdditionsInfo>
  importAdditions(file: string, h: TaskHandlers): Promise<string>

  // Modpacks dos jogadores (não entram no Oblyvium)
  reloadInstances(): Promise<void>
  gameVersions(): Promise<{ id: string; type: string }[]>
  supportedVersions(loader: LoaderId): Promise<string[] | null>
  loaderVersions(loader: LoaderId, mcVersion: string): Promise<{ id: string; stable: boolean }[]>
  createInstance(o: { name: string; mcVersion: string; loader: LoaderId; loaderVersion: string | null; iconPath: string | null }): Promise<string>
  pickImage(): Promise<{ path: string; url: string } | null>
  importMrpack(h: TaskHandlers, file?: string): Promise<string | null>
  installModpack(projectId: string, h: TaskHandlers, versionId?: string): Promise<string>
  /** Versões de um modpack do Modrinth/CurseForge, da mais nova para a mais antiga. */
  modpackVersions(projectId: string): Promise<PackVersion[]>
  /** Versões, atualização e backup do modpack instalado; `switching` = troca que não terminou. */
  instanceVersions(id: string): Promise<InstanceVersions>
  /** Troca para outra versão; devolve os arquivos que o jogador ainda precisa baixar. */
  switchModpack(id: string, versionId: string, h: TaskHandlers): Promise<MissingFile[]>
  /** Volta para a versão do backup da última troca. */
  revertModpack(id: string): Promise<void>
  /** Arquivos do CurseForge bloqueados para launchers, que o jogador baixa no navegador (vazio: nada pendente). */
  modpackMissing(id: string): Promise<MissingFile[]>
  /** Procura os que faltam na pasta Downloads e devolve o que ainda falta; vazio = modpack pronto. */
  takeDownloads(id: string): Promise<MissingFile[]>
  /** Desiste do modpack que esperava downloads. */
  cancelModpack(id: string): Promise<void>
  /** Modpacks do CurseForge que ficaram esperando downloads quando o launcher fechou. */
  pendingModpacks(): Promise<{ id: string; title: string }[]>
  exportMrpack(id: string, versionId: string): Promise<string | null>
  instanceSettings(id: string): InstanceSettings
  /** Tempo jogado em ms de um servidor oficial ou modpack (0 se nunca jogou). */
  playTimeMs(id: string): number
  updateInstance(id: string, patch: InstancePatch): Promise<void>
  setInstanceIcon(id: string, file: string): Promise<void>
  clearInstanceIcon(id: string): Promise<void>
  duplicateInstance(id: string): Promise<string>
  removeInstance(id: string): Promise<void>
  worlds(id: string): Promise<WorldInfo[]>
  removeWorld(id: string, folder: string): Promise<void>
  listFiles(id: string, rel: string): Promise<FileEntry[]>
  openInstancePath(id: string, rel: string): void
  uploadContent(serverId: string, profileId: string, type: ContentType): Promise<number>
  addContentFiles(serverId: string, profileId: string, type: ContentType, files: string[]): Promise<number>

  // Configurações
  launcherSettings(): LauncherSettings
  setLauncherSetting<K extends keyof LauncherSettings>(key: K, value: LauncherSettings[K]): void
  profileSettings(serverId: string, profileId: string): ProfileSettings
  gameSettings(): GameSettings
  setGameSetting(key: 'maxRamGB' | 'width' | 'height' | 'fullscreen', value: number | boolean): void
  /** Grava a memória do preset em todos os servidores oficiais; devolve as configurações já com ela. */
  setPerformancePreset(id: PerformancePreset): Promise<GameSettings>
  language(): string | null
  setLanguage(lang: string): void
  openDataFolder(): void

  // Extras da tela inicial
  /** Jogadores e tempo de resposta da consulta de status (não é o ping dentro do jogo). */
  serverStatus(serverId: string): Promise<{ online: number; max: number; pingMs: number } | null>
  /** O estado que o site publica dos servidores (manutenção, reinício); vazio sem resposta. */
  siteStatus(): Promise<SiteServer[]>
  news(): Promise<Article[] | null>

  // Skins
  skinProfile(): Promise<SkinProfile>
  uploadSkin(dataUrl: string, variant: 'classic' | 'slim'): Promise<SkinProfile>
  resetSkin(): Promise<SkinProfile>
  setCape(capeId: string | null): Promise<SkinProfile>
  skinLibrary(): Promise<LibrarySkin[]>
  addSkinFromFile(): Promise<LibrarySkin | null>
  addSkinFromCurrent(name: string): Promise<LibrarySkin | null>
  renameLibrarySkin(id: string, name: string): Promise<void>
  removeLibrarySkin(id: string): Promise<void>
  applyLibrarySkin(id: string, variant: 'classic' | 'slim'): Promise<SkinProfile>

  // Notificações, atualizações e janela
  pollFeed(): Promise<FeedItem[]>
  markFeedSeen(ids: string[]): void
  onUpdate(cb: (e: UpdateEvent) => void): void
  checkForUpdate(): void
  checkForUpdateNow(): Promise<'none' | 'update' | 'error'>
  downloadUpdate(): void
  installUpdate(): void | Promise<void>
  changelog(): Promise<ChangelogRelease | null>
  /** Convite para o launcher 6.0 beta; null quando não há o que oferecer. */
  betaInvite(): Promise<{ kind: 'install' | 'site'; version: string } | null>
  /** Baixa, confere e abre o instalador do beta; a 5.x fecha em seguida. Rejeita com a mensagem para o jogador. */
  installBeta(onProgress: (percent: number) => void): Promise<void>
  openExternal(url: string): void
  /** O convite do Discord da distribuição, para o "Precisa de ajuda?" dos erros; `null` sem convite. */
  helpLink(): Promise<string | null>
  /** Manda o log (já sem tokens e sem a pasta do usuário) ao mclo.gs e devolve o link. */
  shareLog(text: string): Promise<string>
  showFile(path: string): void
  /** Maximiza ou restaura a janela, como o botão do Windows. */
  toggleMaximize(): void
  onWindowMaximized(cb: (maximized: boolean) => void): void
  windowMinimize(): void
  windowClose(): void
}
