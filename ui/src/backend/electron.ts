/* eslint-disable @typescript-eslint/no-explicit-any */
// Ponte com o launcher real: roda no BrowserWindow do Electron com nodeIntegration,
// e chama os módulos de app/assets/js por require. Nada aqui toca no DOM legado.
import {
  UserError,
  type AccountInfo,
  type Article,
  type Backend,
  type BootResult,
  type ChangelogRelease,
  type ContentFile,
  type ContentType,
  type CrashDraft,
  type FeedItem,
  type GameSettings,
  type InstanceSettings,
  type LaunchHandlers,
  type LauncherSettings,
  type LibrarySkin,
  type PackMod,
  type ProfileInfo,
  type ProfileSettings,
  type ProjectDetails,
  type SceneKey,
  type SearchHit,
  type ServerInfo,
  type SkinProfile,
  type UpdateEvent,
} from './types'
import { t } from '@/i18n'

const w = window as any
const nodeRequire: (id: string) => any = w.require
const path = nodeRequire('path')
const { pathToFileURL } = nodeRequire('url')
const { ipcRenderer, shell } = nodeRequire('electron')
const { fileURLToPath } = nodeRequire('url')
// A página fica em <app>/ui/dist/index.html; os módulos do launcher são resolvidos a partir de <app>.
const appRoot: string = path.resolve(path.dirname(fileURLToPath(window.location.href)), '..', '..')
const req: (id: string) => any = nodeRequire('module').createRequire(path.join(appRoot, 'index.js'))
const fs = req('fs-extra')
const remote = req('@electron/remote')
const mod = (name: string) => req(path.join(appRoot, 'app', 'assets', 'js', name))

const ConfigManager = mod('configmanager')
const Memory = mod('memory')
const Vulkan = mod('vulkan')
const AuthManager = mod('authmanager')
const AuthManagerOffline = req(path.join(appRoot, 'app', 'assets', 'extension', 'offline', 'authmanagerOffline'))
const { DistroAPI } = mod('distromanager')
const ProfileManager = mod('profilemanager')
const ProfileIcons = mod('profileicons')
const ContentManager = mod('contentmanager')
const Modrinth = mod('modrinth')
const CurseForge = mod('curseforge')
const RichText = mod('richtext')
const Notifications = mod('notifications')
const Changelog = mod('changelog')
const isDev: boolean = mod('isdev')
const { MSFT_OPCODE, MSFT_REPLY_TYPE, MSFT_ERROR, WINDOW_OPCODE, SHELL_OPCODE } = mod('ipcconstants')
const DistroSync = mod('core/distrosync')
const LaunchService = mod('core/launchservice')
const CrashReport = mod('crashreport')
const News = mod('core/news')
const Skins = mod('core/skins')
const GameSettingsCore = mod('core/gamesettings')
const Instancias = mod('instancias')
const Mrpack = mod('mrpack')
const Adicoes = mod('adicoes')
const Meta = mod('core/metamodrinth')
const { getServerStatus } = req('helios-core/mojang')

let distro: any = null
let lastExit: any = null
let lastFailure: any = null
let instCache: any[] = []
const INST_KEY = 'oblyvium.instancia'
const REPORT_KEY = 'oblyvium.relatorios'
const REPORT_COOLDOWN_MS = 10 * 60_000

function reportState(): { last: number; hashes: string[] } {
  try {
    const raw = JSON.parse(localStorage.getItem(REPORT_KEY) ?? '{}')
    return { last: Number(raw.last) || 0, hashes: Array.isArray(raw.hashes) ? raw.hashes : [] }
  } catch {
    return { last: 0, hashes: [] }
  }
}

function saveReportState(s: { last: number; hashes: string[] }) {
  try {
    localStorage.setItem(REPORT_KEY, JSON.stringify({ last: s.last, hashes: s.hashes.slice(-50) }))
  } catch {
    return
  }
}
let selectedInstance: string | null = (() => {
  try {
    return localStorage.getItem(INST_KEY)
  } catch {
    return null
  }
})()

async function copyContent(dir: string, type: ContentType, files: string[]): Promise<number> {
  const dest = ContentManager.folder(dir, type)
  await fs.ensureDir(dest)
  for (const f of files) await fs.copy(f, path.join(dest, path.basename(f)), { overwrite: true })
  return files.length
}

function isInst(id: string | null | undefined): id is string {
  return Instancias.isId(id)
}

function dataDir(): string {
  return ConfigManager.getDataDirectory()
}

async function loadInstances() {
  instCache = await Instancias.list(dataDir()).catch(() => [])
  if (selectedInstance && !instCache.some((i) => i.id === selectedInstance)) setSelectedInstance(null)
}

function setSelectedInstance(id: string | null) {
  selectedInstance = id
  try {
    if (id) localStorage.setItem(INST_KEY, id)
    else localStorage.removeItem(INST_KEY)
  } catch {
    return
  }
}

function inst(id: string) {
  const i = instCache.find((x) => x.id === id)
  if (i == null) throw new UserError('Modpack não encontrado', 'Este modpack foi apagado.')
  return i
}

const LOADER_LABEL: Record<string, string> = { vanilla: 'Vanilla', fabric: 'Fabric', forge: 'Forge', neoforge: 'NeoForge' }

function iconUrl(i: any): string | null {
  const p = Instancias.iconPath(dataDir(), i)
  return p ? pathToFileURL(p).href : null
}

function mapInstance(i: any): ServerInfo {
  return {
    id: i.id,
    name: i.name,
    description: '',
    mcVersion: i.mcVersion,
    version: i.loaderVersion ?? '',
    loader: LOADER_LABEL[i.loader] ?? 'Vanilla',
    icon: iconUrl(i),
    background: null,
    address: null,
    main: false,
    scene: sceneFor(i.id, false),
    packModCount: 0,
    group: 'OpenGL',
    kind: 'instance',
  }
}

function instTarget(i: any) {
  return { gameVersion: i.mcVersion, loader: i.loader === 'vanilla' ? null : i.loader }
}

function mapInstanceSettings(i: any): InstanceSettings {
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
    lastPlayed: i.lastPlayed,
    created: i.created,
    source: i.source ? { name: i.source.name ?? null, version: i.source.version ?? null, projectId: i.source.projectId ?? null } : null,
  }
}

const MRPACK_MESSAGES: Record<string, string> = {
  NOT_MRPACK: 'O arquivo não é um modpack do Modrinth (.mrpack).',
  BAD_PATH: 'O modpack tem um caminho de arquivo inválido e foi recusado.',
  BAD_URL: 'O modpack pede arquivos de sites não permitidos e foi recusado.',
  NOT_MODPACK: 'Esse projeto não é um modpack.',
  ICON_FORMAT: 'Use uma imagem PNG, JPG, WEBP ou GIF.',
  ICON_SIZE: 'A imagem precisa ter até 5 MB.',
  NOT_ADDITIONS: 'O arquivo não é um pacote de adições do Oblyvium.',
  EMPTY: 'Nada para compartilhar com essas opções.',
  MISSING: 'O pacote está incompleto. Peça para gerarem de novo.',
}

function instanceError(err: any, title: string): UserError {
  if (err?.code === 'UNSUPPORTED_LOADER') return new UserError(title, 'Modpacks de {loader} ainda não são suportados. Use Fabric, Forge ou vanilla.', { loader: err.data?.loader ?? '' })
  if (err?.code && MRPACK_MESSAGES[err.code]) return new UserError(title, MRPACK_MESSAGES[err.code])
  return asUserError(err, title)
}

const SCENES: SceneKey[] = ['arcane', 'ember', 'tide', 'grove', 'dusk', 'frost']
function sceneFor(id: string, main: boolean): SceneKey {
  if (main) return 'arcane'
  let h = 7
  for (const c of id) h = (h * 31 + c.charCodeAt(0)) >>> 0
  return SCENES[1 + (h % (SCENES.length - 1))]
}

function stripTags(text: unknown) {
  return String(text ?? '').replace(/<[^>]+>/g, '').trim()
}

function server(id: string) {
  const s = distro?.getServerById(id)
  if (s == null) throw new UserError('Servidor não encontrado', 'Este servidor não está mais na distribuição.')
  return s
}

function mapServer(s: any): ServerInfo {
  const raw = s.rawServer
  const target = Modrinth.getServerTarget(s)
  const loader = target.loader === 'forge' ? 'Forge' : target.loader === 'fabric' ? 'Fabric' : 'Vanilla'
  return {
    id: raw.id,
    name: raw.name ?? raw.id,
    description: /\bRunning Minecraft\b/i.test(raw.description ?? '') ? '' : stripTags(raw.description ?? ''),
    mcVersion: raw.minecraftVersion ?? '',
    version: raw.version ?? '',
    loader,
    icon: typeof raw.icon === 'string' && /^(https?|file):/.test(raw.icon) ? raw.icon : null,
    background: typeof raw.background === 'string' && /^https?:/.test(raw.background) ? raw.background : null,
    address: raw.address ?? null,
    main: Boolean(raw.mainServer),
    scene: sceneFor(raw.id, Boolean(raw.mainServer)),
    packModCount: DistroSync.countPackMods(DistroSync.packModTree(s.modules, {})),
    kind: 'official',
    // Mesmo critério do launcher antigo: o id do servidor diz se ele é Vulkan.
    group: raw.id.toLowerCase().includes('vulkan') ? 'Vulkan' : 'OpenGL',
  }
}

/** Depois de carregar a distribuição: mods opcionais, Java e a configuração global do jogo. */
function sync(d: any) {
  DistroSync.syncDistribution(d)
  GameSettingsCore.apply(d, ConfigManager, ProfileManager)
  ConfigManager.save()
}

/** Status do launcher (textos em português do en_US.toml) no idioma da interface. */
function status(text: string) {
  const java = /^Baixando Java (\d+)$/.exec(text)
  if (java) return t('Baixando Java {n}', { n: java[1] })
  const forge = /^Instalando o Forge \((\d+)\/(\d+)\)$/.exec(text)
  if (forge) return t('Instalando o Forge ({n}/{total})', { n: forge[1], total: forge[2] })
  return t(text)
}

function mapProfile(p: any): ProfileInfo {
  return { id: p.id, name: p.name, icon: p.icon, created: p.created ?? null, isDefault: p.id === ProfileManager.DEFAULT_ID }
}

function mapAccount(a: any): AccountInfo {
  return { id: a.uuid, name: a.displayName ?? a.username, kind: a.type === 'microsoft' ? 'microsoft' : a.type === 'offline' ? 'offline' : 'mojang' }
}

function gameDir(serverId: string, profileId: string) {
  if (isInst(serverId)) return Instancias.gameDir(dataDir(), serverId)
  return ProfileManager.getGameDir(serverId, profileId)
}

function configKey(serverId: string, profileId: string) {
  return ProfileManager.configKey(serverId, profileId)
}

// Mesmos textos de [js.mods.error] no en_US.toml, aqui para passarem pelo t().
function modrinthMessage(err: any): string {
  const title = err?.data?.title ?? ''
  const curseforge = err?.source === 'curseforge'
  switch (err?.code) {
    case 'BLOCKED':
      return err.data?.dependency ? t('Não dá para instalar: ele precisa de {title}, que é proibido pela staff.', { title }) : t('{title} é proibido pela staff.', { title })
    case 'ALREADY_INSTALLED':
      return t('{title} já está instalado neste perfil.', { title })
    case 'NO_COMPATIBLE_VERSION':
      return t('{title} não tem versão para este servidor.', { title })
    case 'HASH_MISMATCH':
      return t('O arquivo baixado veio diferente do esperado e foi descartado. Tente novamente.')
    case 'RATE_LIMITED':
      return t('Muitas buscas seguidas, aguarde alguns segundos.')
    case 'DESTINATION_EXISTS':
      return t('Já existe um arquivo com esse nome na pasta.')
    case 'BAD_FILENAME':
      return curseforge ? t('O arquivo anunciado pelo CurseForge tem um nome inválido e foi recusado.') : t('O arquivo anunciado pela Modrinth tem um nome inválido e foi recusado.')
    case 'NO_DOWNLOAD':
      return t('O autor de {title} só permite baixar pelo site do CurseForge.', { title })
    case 'UNSUPPORTED_TYPE':
      return t('Esse tipo de conteúdo não é suportado pelo launcher.')
    case 'EBUSY':
    case 'EPERM':
    case 'EACCES':
      return t('O arquivo está em uso pelo jogo. Feche o Minecraft e tente de novo.')
    case 'ENOENT':
    case 'ENOSPC':
      return t('Não foi possível ler a pasta do perfil.')
    default:
      return curseforge ? t('Não foi possível falar com o CurseForge. Verifique a conexão e tente de novo.') : t('Não foi possível falar com o Modrinth. Verifique a conexão e tente de novo.')
  }
}

// Mensagens do core/skins.js, por código.
const SKIN_MESSAGES: Record<string, string> = {
  TOO_LARGE: 'O arquivo é grande demais para uma skin.',
  NOT_PNG: 'Escolha um arquivo .png.',
  BAD_SIZE: 'A skin precisa ter 64×64 pixels.',
  NETWORK: 'Sem conexão com os servidores do Minecraft.',
  UNAUTHORIZED: 'A sessão expirou. Entre de novo na conta.',
  RATE_LIMITED: 'Muitas trocas seguidas. Tente de novo em alguns minutos.',
  HTTP: 'Os servidores do Minecraft recusaram o pedido.',
  BAD_URL: 'Endereço de textura inválido.',
  NOT_FOUND: 'Skin não encontrada na biblioteca.',
  LIBRARY_FULL: 'A biblioteca aceita até 60 skins.',
}

function asUserError(err: any, title: string): UserError {
  if (err instanceof UserError) return err
  if (err?.title && (err.desc || err.message)) return new UserError(stripTags(err.title), stripTags(err.desc ?? err.message))
  if (err instanceof Skins.SkinError) return new UserError(title, SKIN_MESSAGES[err.code] ?? err.message)
  if (err instanceof Modrinth.ModrinthError || err?.code) return new UserError(title, modrinthMessage(err))
  const message = err?.message ?? (err != null ? String(err) : '')
  return new UserError(title, message || 'Algo deu errado. Tente de novo; se continuar, envie o relatório para a staff.')
}

function failed(contexto: string, serverId: string | null, err: any, title: string): UserError {
  const shown = asUserError(err, title)
  lastFailure = { contexto, serverId: serverId ?? 'desconhecido', titulo: shown.title, mensagem: shown.message, detalhe: CrashReport.detalheDoErro(err), em: Date.now() }
  void CrashReport.registrarFalha(ConfigManager.getLauncherDirectory(), lastFailure)
  return shown
}

function waitDistributionIndex(): Promise<boolean> {
  return new Promise((resolve) => {
    let done = false
    const finish = (v: boolean) => {
      if (!done) {
        done = true
        resolve(v)
      }
    }
    if (typeof w.distributionIndexResult === 'boolean') finish(w.distributionIndexResult)
    ipcRenderer.once('distributionIndexDone', (_e: unknown, res: boolean) => finish(res))
    const t = setInterval(() => {
      if (typeof w.distributionIndexResult === 'boolean') {
        clearInterval(t)
        finish(w.distributionIndexResult)
      }
    }, 100)
  })
}

// Pacotes do servidor e conteúdo instalado: só para não instalar duplicado.
let packProjects: { serverId: string; promise: Promise<Set<string>> } | null = null
function getPackProjects(s: any, strict: boolean): Promise<Set<string>> {
  if (packProjects == null || packProjects.serverId !== s.rawServer.id || strict) {
    const promise = Modrinth.getModpackProjects(s, { download: strict, extra: CurseForge.projectIds })
    packProjects = { serverId: s.rawServer.id, promise }
    promise.catch(() => {
      if (packProjects?.promise === promise) packProjects = null
    })
  }
  return strict ? packProjects.promise : packProjects.promise.catch(() => new Set<string>())
}

const pendingUpdates = new Map<string, any>()
let installQueue: Promise<unknown> = Promise.resolve()

function selectedTarget(): { s: any; dir: string; target: any; blocklist: Set<string> } {
  if (isInst(selectedInstance)) {
    const i = inst(selectedInstance)
    return { s: null, dir: Instancias.gameDir(dataDir(), i.id), target: instTarget(i), blocklist: new Set<string>() }
  }
  const s = server(ConfigManager.getSelectedServer())
  const p = ProfileManager.getSelected(s.rawServer.id)
  return { s, dir: gameDir(s.rawServer.id, p.id), target: Modrinth.getServerTarget(s), blocklist: Modrinth.getBlocklist(s) }
}

function packFor(s: any, strict: boolean): Promise<Set<string>> {
  return s == null ? Promise.resolve(new Set<string>()) : getPackProjects(s, strict)
}

async function bufToDataUrl(buf: Uint8Array) {
  let bin = ''
  const bytes = new Uint8Array(buf)
  for (let i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i])
  return 'data:image/png;base64,' + btoa(bin)
}

function dataUrlToBuffer(dataUrl: string) {
  const m = /^data:image\/png;base64,(.+)$/.exec(dataUrl)
  if (!m) throw new UserError('Skin inválida', 'Escolha um arquivo .png.')
  return nodeRequire('buffer').Buffer.from(m[1], 'base64')
}

async function mcToken(): Promise<string> {
  const acc = ConfigManager.getSelectedAccount()
  if (acc == null || acc.type !== 'microsoft') {
    throw new UserError('Skins indisponíveis', 'Skins só podem ser trocadas em contas Microsoft.')
  }
  const ok = await AuthManager.validateSelected()
  if (!ok) throw new UserError('Sessão expirada', 'Entre de novo na conta Microsoft para trocar a skin.')
  return ConfigManager.getSelectedAccount().accessToken
}

async function libraryEntry(e: any): Promise<LibrarySkin> {
  const { buf } = await Skins.readLibrarySkin(ConfigManager.getDataDirectory(), e.id)
  return { id: e.id, name: e.name, variant: e.variant, dataUrl: await bufToDataUrl(buf) }
}

let feedEtag: string | null = null
let feedCache: any = null
let feedClock: any = null

export function createElectronBackend(): Backend {
  return {
    kind: 'electron',
    appVersion: remote.app.getVersion(),
    isDev,

    async boot(): Promise<BootResult> {
      const ok = await waitDistributionIndex()
      if (!ok) {
        return { ok: false, message: 'Não foi possível carregar a lista de servidores. Verifique a conexão e abra o launcher de novo.' }
      }
      distro = await DistroAPI.getDistribution()
      sync(distro)
      await loadInstances()
      if (ConfigManager.getLauncherMaximized()) ipcRenderer.send(WINDOW_OPCODE.MAXIMIZE)
      if (!isDev) ipcRenderer.send('autoUpdateAction', 'initAutoUpdater', ConfigManager.getAllowPrerelease())
      LaunchService.updateLauncherPresence()
      return { ok: true, firstLaunch: ConfigManager.isFirstLaunch() || Object.keys(ConfigManager.getAuthAccounts()).length === 0 }
    },

    async refreshDistribution() {
      distro = await DistroAPI.refreshDistributionOrFallback()
      sync(distro)
    },

    servers() {
      return [...(distro?.servers ?? []).filter((s: any) => s.rawServer.id !== 'SELECT' && s.rawServer.mobile == null).map(mapServer), ...instCache.map(mapInstance)]
    },
    selectedServerId() {
      return selectedInstance ?? ConfigManager.getSelectedServer() ?? null
    },
    selectServer(id) {
      if (isInst(id)) {
        inst(id)
        setSelectedInstance(id)
        return
      }
      server(id)
      setSelectedInstance(null)
      ConfigManager.setSelectedServer(id)
      ConfigManager.save()
      LaunchService.updateLauncherPresence()
    },
    profiles(serverId) {
      if (isInst(serverId)) {
        const i = inst(serverId)
        return [{ id: ProfileManager.DEFAULT_ID, name: i.name, icon: 'espada', created: i.created, isDefault: true }]
      }
      return ProfileManager.list(serverId).map(mapProfile)
    },
    selectedProfileId(serverId) {
      if (isInst(serverId)) return ProfileManager.DEFAULT_ID
      return ProfileManager.getSelected(serverId).id
    },
    selectProfile(serverId, profileId) {
      if (isInst(serverId)) return
      if (LaunchService.isBusy() || LaunchService.isRunning()) throw new UserError('Jogo aberto', 'Troque de perfil depois de fechar o jogo.')
      ProfileManager.select(serverId, profileId)
    },
    updateProfile(serverId, profileId, o) {
      ProfileManager.update(serverId, profileId, o)
    },
    async removeProfile(serverId, profileId) {
      if (LaunchService.isBusy() || LaunchService.isRunning()) throw new UserError('Jogo aberto', 'Feche o jogo antes de excluir um perfil.')
      try {
        await ProfileManager.remove(serverId, profileId)
      } catch (err) {
        throw asUserError(err, 'Não foi possível excluir o perfil')
      }
    },
    profileIcons() {
      return ProfileManager.ICONS.map((name: string) => ({ name, label: ProfileIcons.LABELS?.[name] ?? name, svg: ProfileIcons.svg(name).outerHTML }))
    },
    validateProfileName(name) {
      return ProfileManager.validateName(name) == null ? 'Use de 1 a 32 caracteres.' : null
    },

    accounts() {
      return Object.values(ConfigManager.getAuthAccounts()).map(mapAccount)
    },
    selectedAccountId() {
      return ConfigManager.getSelectedAccount()?.uuid ?? null
    },
    selectAccount(id) {
      ConfigManager.setSelectedAccount(id)
      ConfigManager.save()
    },
    async validateSelectedAccount() {
      if (ConfigManager.getSelectedAccount() == null) return true
      try {
        return await AuthManager.validateSelected()
      } catch {
        return true
      }
    },
    loginMicrosoft() {
      return new Promise<AccountInfo | null>((resolve, reject) => {
        ipcRenderer.once(MSFT_OPCODE.REPLY_LOGIN, async (_e: unknown, ...args: any[]) => {
          if (args[0] === MSFT_REPLY_TYPE.ERROR) {
            if (args[1] === MSFT_ERROR.NOT_FINISHED) resolve(null)
            else reject(new UserError('Login já aberto', 'A janela de login da Microsoft já está aberta.'))
            return
          }
          const query = args[1] ?? {}
          if (query.error) {
            if (query.error === 'access_denied') resolve(null)
            else reject(new UserError('Erro no login da Microsoft', stripTags(query.error_description ?? query.error)))
            return
          }
          try {
            const acc = await AuthManager.addMicrosoftAccount(query.code)
            resolve(mapAccount(acc))
          } catch (err) {
            reject(asUserError(err, 'Não foi possível entrar com a Microsoft'))
          }
        })
        ipcRenderer.send(MSFT_OPCODE.OPEN_LOGIN, 'ok', 'cancel')
      })
    },
    async loginOffline(name) {
      if (!/^[a-zA-Z0-9_]{3,16}$/.test(name)) {
        throw new UserError('Nome inválido', 'Use de 3 a 16 letras, números ou _.')
      }
      const acc = await AuthManagerOffline.addOfflineAccount(name)
      ConfigManager.save()
      return mapAccount(acc)
    },
    async logout(id) {
      const acc = ConfigManager.getAuthAccount(id)
      if (acc == null) return true
      if (acc.type === 'microsoft') {
        const isLast = Object.keys(ConfigManager.getAuthAccounts()).length === 1
        const ok = await new Promise<boolean>((resolve, reject) => {
          ipcRenderer.once(MSFT_OPCODE.REPLY_LOGOUT, (_e: unknown, ...args: any[]) => {
            if (args[0] === MSFT_REPLY_TYPE.SUCCESS) resolve(true)
            else if (args[1] === MSFT_ERROR.NOT_FINISHED) resolve(false)
            else reject(new UserError('Logout já aberto', 'A janela de logout da Microsoft já está aberta.'))
          })
          ipcRenderer.send(MSFT_OPCODE.OPEN_LOGOUT, id, isLast)
        })
        if (!ok) return false
        await AuthManager.removeMicrosoftAccount(id)
      } else if (acc.type === 'offline') {
        await AuthManager.removeMicrosoftAccount(id)
      } else {
        await AuthManager.removeMojangAccount(id)
      }
      return true
    },

    async launch(h: LaunchHandlers) {
      if (isInst(selectedInstance)) {
        const id = selectedInstance
        try {
          return await LaunchService.launchInstance(id, {
            ...h,
            onStatus: (text: string) => h.onStatus(status(text)),
            onExit: async (r: any) => {
              lastExit = r
              await loadInstances()
              h.onExit({ code: r.code, started: r.started, crashReport: r.crashReport, stoppedByPlayer: r.stoppedByPlayer })
            },
          })
        } catch (err) {
          throw failed('Falha ao abrir o jogo', id, err, 'Não foi possível abrir o jogo')
        }
      }
      try {
        return await LaunchService.launch({
          ...h,
          onStatus: (text: string) => h.onStatus(status(text)),
          onBlocked: (items: any[]) => h.onBlocked(items.map((i) => ({ title: i.title, type: i.type }))),
          onDistro: (d: any) => {
            distro = d
          },
          onExit: (r: any) => {
            lastExit = r
            h.onExit({ code: r.code, started: r.started, crashReport: r.crashReport, stoppedByPlayer: r.stoppedByPlayer })
          },
        })
      } catch (err) {
        throw failed('Falha ao abrir o jogo', ConfigManager.getSelectedServer(), err, 'Não foi possível abrir o jogo')
      }
    },
    stop() {
      LaunchService.stop()
    },
    // A 5.x não sobrevive a um reload da janela com o jogo aberto.
    async openGames() {
      return []
    },
    async preparingTarget() {
      return null
    },
    async reattachGame() {
      return null
    },
    async prefetchServer() {
      return false
    },
    async missingDownload() {
      return 0
    },
    async prepareCrashReport() {
      const e = lastExit
      if (e == null || e.code == null || e.instance) return null
      const { drops, kick }: { drops: string[]; kick: string | null } =
        e.code === 0 ? await CrashReport.sessionDrops(e.gameDir, e.startedAt) : { drops: [], kick: null }
      if (e.code === 0 && drops.length === 0) {
        if (kick == null) return null
        const system = { os: '', java: '', totalRamMb: 0, maxRamMb: 0, mods: [], gpus: [] }
        return { serverId: e.serverId, code: e.code, files: [], system, kick } as CrashDraft
      }
      let maxRam: string | null = null
      try {
        maxRam = ConfigManager.getMaxRAM(e.configKey)
      } catch {
        maxRam = null
      }
      const gpuDevices = await ipcRenderer.invoke(SHELL_OPCODE.GPU_INFO).catch(() => [])
      const target = distro?.getServerById(e.serverId)
      const [{ files, system }, network] = await Promise.all([
        CrashReport.collect({
          gameDir: e.gameDir,
          crashReport: e.crashReport,
          startedAt: e.startedAt,
          maxRam,
          secrets: [e.accessToken],
          gpuDevices,
          ...(drops.length ? { eventos: async () => null } : {}),
        }),
        target?.hostname
          ? CrashReport.networkCheck({ host: target.hostname, port: target.port, status: (h: string, p: number) => getServerStatus(47, h, p) }).catch(() => null)
          : null,
      ])
      if (network) files.push({ name: 'conexao.txt', content: network })
      if (drops.length) files.unshift({ name: 'queda.txt', content: CrashReport.dropFile(drops) })
      return { serverId: e.serverId, code: e.code, files, system, ...(drops.length ? { drops } : {}) } as CrashDraft
    },
    async prepareLaunchFailureReport() {
      const f = lastFailure
      if (f == null) return null
      lastFailure = null
      const gpuDevices = await ipcRenderer.invoke(SHELL_OPCODE.GPU_INFO).catch(() => [])
      const acc = ConfigManager.getSelectedAccount()
      const { files, system } = await CrashReport.launchFailureReport(ConfigManager.getLauncherDirectory(), f, { secrets: [acc?.accessToken], gpuDevices })
      return { serverId: f.serverId, code: -3, files, system, failure: { title: f.titulo, message: f.mensagem } } as CrashDraft
    },
    async pendingCrashReport() {
      const dir = ConfigManager.getLauncherDirectory()
      const failure = await CrashReport.pendingUpdateFailure(dir)
      if (failure != null) {
        const gpuDevices = await ipcRenderer.invoke(SHELL_OPCODE.GPU_INFO).catch(() => [])
        const acc = ConfigManager.getSelectedAccount()
        const { files, system } = await CrashReport.updateFailureReport(dir, failure, { secrets: [acc?.accessToken], gpuDevices })
        return { serverId: 'launcher', code: -2, files, system, update: { from: failure.de, to: failure.para } } as CrashDraft
      }
      const seen = await CrashReport.readSeen(dir)
      const found = await CrashReport.pendingHsErr(ConfigManager.getInstanceDirectory(), seen)
      if (found == null) return null
      const gpuDevices = await ipcRenderer.invoke(SHELL_OPCODE.GPU_INFO).catch(() => [])
      const acc = ConfigManager.getSelectedAccount()
      let maxRam: string | null = null
      try {
        maxRam = ConfigManager.getMaxRAM(found.serverId)
      } catch {
        maxRam = null
      }
      const { files, system } = await CrashReport.collect({ gameDir: found.gameDir, crashReport: null, startedAt: found.mtime - 60_000, maxRam, secrets: [acc?.accessToken], gpuDevices })
      return { serverId: found.serverId, code: -1, files, system } as CrashDraft
    },
    async dismissCrashReport() {
      await CrashReport.clearUpdateFailure(ConfigManager.getLauncherDirectory())
      await CrashReport.writeSeen(ConfigManager.getLauncherDirectory())
    },
    async memoryWarning(serverId: string, profileId: string) {
      try {
        const maxRam = isInst(serverId) ? (inst(serverId).ramMb ?? Math.round((ConfigManager.getGlobalMaxRAM() ?? 4) * 1024)) : CrashReport.ramMb(ConfigManager.getMaxRAM(configKey(serverId, profileId)))
        return await Memory.memoryWarning(w.process.getSystemMemoryInfo(), maxRam)
      } catch {
        return null
      }
    },
    async vulkanProblem(serverId: string) {
      if (!serverId.toLowerCase().includes('vulkan')) return null
      return (await Vulkan.vulkanProblem().catch(() => null)) ? true : null
    },
    async sendCrashReport(draft: CrashDraft, description: string) {
      const acc = ConfigManager.getSelectedAccount()
      try {
        await CrashReport.send({ nick: acc?.displayName ?? 'desconhecido', serverId: draft.serverId, exitCode: draft.code, description, system: draft.system, files: draft.files })
      } catch (err) {
        throw new UserError('Relatório não enviado', err instanceof Error ? err.message : String(err))
      }
      if (draft.logHash) {
        const s = reportState()
        saveReportState({ last: Date.now(), hashes: [...s.hashes, draft.logHash] })
      }
    },
    async prepareLogReport(serverId: string, profileId: string) {
      const dir = gameDir(serverId, profileId)
      const logFile = path.join(dir, 'logs', 'latest.log')
      let st: any
      try {
        st = await fs.stat(logFile)
      } catch {
        throw new UserError('Sem log para enviar', 'Abra o jogo uma vez com este modpack para gerar o log.')
      }
      const hash = nodeRequire('crypto').createHash('sha1').update(await fs.readFile(logFile)).digest('hex')
      const s = reportState()
      if (s.hashes.includes(hash)) throw new UserError('Log já enviado', 'Este log já foi enviado para a staff. Abra o jogo de novo para gerar um log novo.')
      const wait = s.last + REPORT_COOLDOWN_MS - Date.now()
      if (wait > 0) throw new UserError('Aguarde para enviar de novo', 'Você enviou um relatório há pouco. Tente de novo em {min} min.', { min: Math.ceil(wait / 60_000) })
      const gpuDevices = await ipcRenderer.invoke(SHELL_OPCODE.GPU_INFO).catch(() => [])
      const acc = ConfigManager.getSelectedAccount()
      let maxRam: string | null = null
      try {
        maxRam = ConfigManager.getMaxRAM(configKey(serverId, profileId))
      } catch {
        maxRam = null
      }
      const { files, system } = await CrashReport.collect({ gameDir: dir, crashReport: null, startedAt: st.mtimeMs - 3 * 3_600_000, maxRam, secrets: [acc?.accessToken], gpuDevices })
      const code = lastExit?.serverId === serverId && typeof lastExit.code === 'number' ? lastExit.code : 0
      return { serverId, code, files, system, manual: true, logHash: hash } as CrashDraft
    },
    pathForFile(file: File) {
      return nodeRequire('electron').webUtils.getPathForFile(file) as string
    },
    async verifyFiles(h) {
      try {
        return await LaunchService.verifyOnly({ ...h, onStatus: (text: string) => h.onStatus(status(text)), onDistro: (d: any) => (distro = d) })
      } catch (err) {
        throw failed('Falha ao verificar os arquivos', selectedInstance ?? ConfigManager.getSelectedServer(), err, 'Não foi possível verificar os arquivos')
      }
    },

    async listContent(serverId, profileId, type) {
      const dir = gameDir(serverId, profileId)
      const files = await ContentManager.describe(dir, type)
      let updates = new Map<string, any>()
      const recognised = files.filter((f: any) => f.project != null && !CurseForge.isId(f.project.id))
      const target = isInst(serverId) ? instTarget(inst(serverId)) : Modrinth.getServerTarget(server(serverId))
      if (recognised.length > 0 && !(type === 'mod' && target.loader == null)) {
        try {
          updates = await Modrinth.checkUpdates(
            recognised.map((f: any) => ({ path: f.path, type })),
            target,
          )
        } catch {
          // Sem Modrinth, a lista aparece sem atualizações.
        }
      }
      return files.map((f: any): ContentFile => {
        const up = updates.get(f.path)
        if (up) pendingUpdates.set(`${dir}|${type}|${f.fileName}`, up)
        return {
          fileName: f.fileName,
          type,
          enabled: f.enabled,
          title: f.project?.title ?? f.fileName.replace(/\.disabled$/, '').replace(/\.(jar|zip)$/, ''),
          projectId: f.project?.id ?? null,
          iconUrl: f.project?.iconUrl ?? null,
          version: f.version?.number ?? null,
          update: up ? { id: up.id, number: up.version_number } : null,
        }
      })
    },
    async setContentEnabled(serverId, profileId, type, fileName, enabled) {
      try {
        await ContentManager.setEnabled(gameDir(serverId, profileId), type, fileName, enabled)
      } catch (err) {
        throw asUserError(err, 'Não foi possível alterar o item')
      }
    },
    async removeContent(serverId, profileId, type, fileName) {
      const dir = gameDir(serverId, profileId)
      try {
        if (type !== 'mod') await ContentManager.setEnabled(dir, type, fileName, false)
        const dest = path.join(ContentManager.folder(dir, type), fileName)
        const res = await ipcRenderer.invoke('TRASH_ITEM', dest)
        if (!res.result) await ContentManager.remove(dir, type, fileName)
      } catch (err) {
        throw asUserError(err, 'Não foi possível remover o item')
      }
    },
    async updateContent(serverId, profileId, type, fileName) {
      const dir = gameDir(serverId, profileId)
      const ver = pendingUpdates.get(`${dir}|${type}|${fileName}`)
      if (ver == null) return
      try {
        await ContentManager.updateFile(dir, type, fileName, ver)
        pendingUpdates.delete(`${dir}|${type}|${fileName}`)
      } catch (err) {
        throw asUserError(err, 'Não foi possível atualizar')
      }
    },
    openContentFolder(serverId, profileId, type) {
      const dir = ContentManager.folder(gameDir(serverId, profileId), type)
      fs.ensureDir(dir).then(() => shell.openPath(dir))
    },
    packMods(serverId, profileId): PackMod[] {
      if (isInst(serverId)) return []
      return DistroSync.getPackMods(server(serverId), configKey(serverId, profileId))
    },
    setPackModEnabled(serverId, profileId, p, enabled) {
      DistroSync.setPackModEnabled(configKey(serverId, profileId), p, enabled)
    },
    async screenshots(serverId, profileId) {
      const dir = path.join(gameDir(serverId, profileId), 'screenshots')
      try {
        const names: string[] = (await fs.readdir(dir)).filter((n: string) => /\.(png|jpe?g)$/i.test(n))
        const withTime = await Promise.all(names.map(async (n) => ({ n, t: (await fs.stat(path.join(dir, n))).mtimeMs })))
        return withTime
          .sort((a, b) => b.t - a.t)
          .slice(0, 60)
          .map(({ n }) => ({ name: n, url: pathToFileURL(path.join(dir, n)).href }))
      } catch {
        return []
      }
    },
    async latestLog(serverId, profileId) {
      try {
        const text: string = await fs.readFile(path.join(gameDir(serverId, profileId), 'logs', 'latest.log'), 'utf8')
        const lines = text.split(/\r?\n/)
        return lines.slice(-400).join('\n')
      } catch {
        return null
      }
    },
    openGameFolder(serverId, profileId, sub) {
      const dir = sub ? path.join(gameDir(serverId, profileId), sub) : gameDir(serverId, profileId)
      fs.ensureDir(dir).then(() => shell.openPath(dir))
    },

    async categories(type, source) {
      try {
        if (source === 'curseforge') return await CurseForge.getCategories(type)
        return await Modrinth.getCategories(type)
      } catch {
        return []
      }
    },
    async search(o) {
      if (o.type === 'modpack') {
        try {
          const res = await Modrinth.searchModpacks(o)
          return {
            total: res.total,
            pageSize: res.pageSize,
            hits: res.hits.map(
              (h: any): SearchHit => ({
                id: h.project_id,
                slug: h.slug,
                title: h.title,
                author: h.author,
                description: h.description,
                iconUrl: h.icon_url || null,
                downloads: h.downloads,
                follows: h.follows,
                updated: h.date_modified ?? null,
                categories: (h.categories ?? []).filter((c: string) => !['fabric', 'forge', 'neoforge', 'quilt'].includes(c)),
                installed: instCache.some((i) => i.source?.projectId === h.project_id),
              }),
            ),
          }
        } catch (err) {
          throw asUserError(err, 'Busca indisponível')
        }
      }
      const { s, dir, target, blocklist } = selectedTarget()
      try {
        const [pack, installed] = await Promise.all([packFor(s, false), ContentManager.installedProjects(dir).catch(() => new Set())])
        if (o.source === 'curseforge') {
          const cf = await CurseForge.search(o, target, blocklist, pack)
          return {
            total: cf.total,
            pageSize: cf.pageSize,
            hits: cf.hits.map(
              (m: any): SearchHit => ({
                id: CurseForge.toId(m.id),
                slug: m.slug,
                title: m.name,
                author: m.authors?.[0]?.name ?? '',
                description: m.summary ?? '',
                iconUrl: m.logo?.thumbnailUrl || null,
                downloads: m.downloadCount ?? 0,
                follows: m.thumbsUpCount ?? 0,
                updated: m.dateModified ?? null,
                categories: (m.categories ?? []).map((c: any) => c.name),
                installed: installed.has(CurseForge.toId(m.id)) || installed.has(`slug:${String(m.slug).toLowerCase()}`),
              }),
            ),
          }
        }
        const res = await Modrinth.search(o, target, blocklist, pack)
        return {
          total: res.total,
          pageSize: res.pageSize,
          hits: res.hits.map(
            (h: any): SearchHit => ({
              id: h.project_id,
              slug: h.slug,
              title: h.title,
              author: h.author,
              description: h.description,
              iconUrl: h.icon_url || null,
              downloads: h.downloads,
              follows: h.follows,
              updated: h.date_modified ?? null,
              categories: h.categories ?? [],
              installed: installed.has(h.project_id),
            }),
          ),
        }
      } catch (err) {
        throw asUserError(err, 'Busca indisponível')
      }
    },
    async project(idOrSlug) {
      const { dir, target } = selectedTarget()
      if (CurseForge.isId(idOrSlug)) {
        try {
          const m = await CurseForge.getProject(idOrSlug)
          const type: ContentType = CurseForge.typeOf(m) ?? 'mod'
          const [installed, body, file] = await Promise.all([
            ContentManager.installedProjects(dir).catch(() => new Set()),
            CurseForge.getDescription(idOrSlug).catch(() => ''),
            CurseForge.getCompatibleFile(idOrSlug, type, target).catch(() => null),
          ])
          const details: ProjectDetails = {
            id: CurseForge.toId(m.id),
            slug: m.slug,
            title: m.name,
            description: m.summary ?? '',
            bodyHtml: RichText.render(body ?? ''),
            iconUrl: m.logo?.thumbnailUrl || null,
            downloads: m.downloadCount ?? 0,
            follows: m.thumbsUpCount ?? 0,
            updated: m.dateModified ?? null,
            categories: (m.categories ?? []).map((c: any) => c.name),
            gallery: (m.screenshots ?? []).filter((g: any) => /^https:/.test(g.url)).map((g: any) => ({ url: g.url, title: g.title ?? null })),
            license: null,
            sourceUrl: m.links?.sourceUrl || null,
            source: 'curseforge',
            pageUrl: m.links?.websiteUrl || `https://www.curseforge.com/minecraft/mc-mods/${m.slug}`,
            type,
            installed: installed.has(CurseForge.toId(m.id)) || installed.has(`slug:${String(m.slug).toLowerCase()}`),
            compatibleVersion: file ? { id: String(file.id), number: file.displayName, date: file.fileDate ?? null } : null,
          }
          return details
        } catch (err) {
          throw asUserError(err, 'Projeto indisponível')
        }
      }
      try {
        const p = await Modrinth.getProject(idOrSlug)
        if (p.project_type === 'modpack') {
          const ver = await Mrpack.modpackVersion(p.id).catch(() => null)
          const details: ProjectDetails = {
            id: p.id,
            slug: p.slug,
            title: p.title,
            description: p.description,
            bodyHtml: RichText.render(p.body ?? ''),
            iconUrl: p.icon_url || null,
            downloads: p.downloads,
            follows: p.followers,
            updated: p.updated ?? null,
            categories: (p.categories ?? []).filter((c: string) => !['fabric', 'forge', 'neoforge', 'quilt'].includes(c)),
            gallery: (p.gallery ?? []).filter((g: any) => /^https:/.test(g.url)).map((g: any) => ({ url: g.url, title: g.title ?? null })),
            license: p.license?.name ?? p.license?.id ?? null,
            sourceUrl: p.source_url ?? null,
            source: 'modrinth',
            pageUrl: `https://modrinth.com/modpack/${p.slug}`,
            type: 'modpack',
            installed: instCache.some((i) => i.source?.projectId === p.id),
            compatibleVersion: ver ? { id: ver.id, number: `${ver.version_number} · ${ver.game_versions?.[0] ?? ''} · ${(ver.loaders ?? []).join(', ')}`, date: ver.date_published ?? null } : null,
          }
          return details
        }
        const type: ContentType = p.project_type === 'shader' ? 'shader' : p.project_type === 'resourcepack' ? 'resourcepack' : 'mod'
        const [installed, ver] = await Promise.all([
          ContentManager.installedProjects(dir).catch(() => new Set()),
          Modrinth.getCompatibleVersion(p.id, type, target).catch(() => null),
        ])
        const details: ProjectDetails = {
          id: p.id,
          slug: p.slug,
          title: p.title,
          description: p.description,
          bodyHtml: RichText.render(p.body ?? ''),
          iconUrl: p.icon_url || null,
          downloads: p.downloads,
          follows: p.followers,
          updated: p.updated ?? null,
          categories: p.categories ?? [],
          gallery: (p.gallery ?? []).filter((g: any) => /^https:/.test(g.url)).map((g: any) => ({ url: g.url, title: g.title ?? null })),
          license: p.license?.name ?? p.license?.id ?? null,
          sourceUrl: p.source_url ?? null,
          source: 'modrinth',
          pageUrl: `https://modrinth.com/project/${p.slug}`,
          type,
          installed: installed.has(p.id),
          compatibleVersion: ver ? { id: ver.id, number: ver.version_number, date: ver.date_published ?? null } : null,
        }
        return details
      } catch (err) {
        throw asUserError(err, 'Projeto indisponível')
      }
    },
    async install(projectId) {
      const { s, dir, target, blocklist } = selectedTarget()
      const run = installQueue.then(async () => {
        const [pack, installed] = await Promise.all([packFor(s, true), ContentManager.installedProjects(dir)])
        await (CurseForge.isId(projectId) ? CurseForge : Modrinth).install(projectId, target, dir, installed, blocklist, pack)
      })
      installQueue = run.catch(() => {})
      try {
        await run
      } catch (err) {
        throw asUserError(err, 'Não foi possível instalar')
      }
    },

    async exportAdditions(serverId, profileId, include) {
      const s = server(serverId)
      const name = (s.rawServer.name ?? serverId).replace(/[<>:"/\\|?*]/g, '')
      const res = await remote.dialog.showSaveDialog(remote.getCurrentWindow(), {
        title: t('Compartilhar adições'),
        defaultPath: `${name}-adicoes${Adicoes.EXTENSION}`,
        filters: [{ name: 'Oblyvium', extensions: ['oblyvium'] }],
      })
      if (res.canceled || !res.filePath) return null
      try {
        const counts = await Adicoes.exportFile(gameDir(serverId, profileId), mapServer(s), res.filePath, include)
        return { file: res.filePath as string, counts }
      } catch (err) {
        throw instanceError(err, 'Não foi possível exportar as adições')
      }
    },
    async pickAdditions() {
      const res = await remote.dialog.showOpenDialog(remote.getCurrentWindow(), {
        title: t('Escolha um pacote de adições (.oblyvium)'),
        properties: ['openFile'],
        filters: [{ name: 'Oblyvium', extensions: ['oblyvium'] }],
      })
      return res.canceled || res.filePaths.length === 0 ? null : (res.filePaths[0] as string)
    },
    async describeAdditions(file) {
      try {
        const d = Adicoes.describe(file)
        const target = distro?.getServerById(d.server.id)
        return {
          serverId: d.server.id,
          serverName: target?.rawServer?.name ?? d.server.nome ?? d.server.id,
          available: target != null && target.rawServer.mobile == null,
          minecraft: d.server.minecraft ?? null,
          mcMismatch: target != null && d.server.minecraft != null && target.rawServer.minecraftVersion !== d.server.minecraft,
          counts: d.counts,
        }
      } catch (err) {
        throw instanceError(err, 'Pacote inválido')
      }
    },
    async importAdditions(file, h) {
      const d = Adicoes.describe(file)
      const s = server(d.server.id)
      const serverId = s.rawServer.id
      if (LaunchService.isBusy() || LaunchService.isRunning()) throw new UserError('Jogo aberto', 'Feche o jogo antes de importar as adições.')
      const p = ProfileManager.getSelected(serverId)
      try {
        await Adicoes.importFile(gameDir(serverId, p.id), file, { onProgress: (x: any) => h.onProgress(x.percent ?? 0) })
        return serverId as string
      } catch (err) {
        throw instanceError(err, 'Não foi possível importar as adições')
      }
    },
    async reloadInstances() {
      await loadInstances()
    },
    async gameVersions() {
      try {
        return (await Meta.gameVersions()).map((v: any) => ({ id: v.id, type: v.type }))
      } catch (err) {
        throw instanceError(err, 'Versões indisponíveis')
      }
    },
    async supportedVersions(loader) {
      try {
        const s = await Meta.supportedGameVersions(loader)
        return s ? [...s] as string[] : null
      } catch (err) {
        throw instanceError(err, 'Versões indisponíveis')
      }
    },
    async loaderVersions(loader, mcVersion) {
      try {
        return (await Meta.loaderVersions(loader, mcVersion)).map((l: any) => ({ id: l.id, stable: l.stable }))
      } catch (err) {
        throw instanceError(err, 'Versões indisponíveis')
      }
    },
    async createInstance(o) {
      try {
        const loaderVersion = o.loader === 'vanilla' ? null : (o.loaderVersion ?? (await Meta.defaultLoaderVersion(o.loader, o.mcVersion)))
        const i = await Instancias.create(dataDir(), { name: o.name, mcVersion: o.mcVersion, loader: o.loader, loaderVersion })
        if (o.iconPath) await Instancias.setIcon(dataDir(), i.id, o.iconPath).catch(() => undefined)
        await loadInstances()
        return i.id as string
      } catch (err) {
        throw instanceError(err, 'Não foi possível criar o modpack')
      }
    },
    async pickImage() {
      const res = await remote.dialog.showOpenDialog(remote.getCurrentWindow(), {
        title: t('Escolha uma imagem para o modpack'),
        properties: ['openFile'],
        filters: [{ name: t('Imagem'), extensions: ['png', 'jpg', 'jpeg', 'webp', 'gif'] }],
      })
      if (res.canceled || res.filePaths.length === 0) return null
      const file = res.filePaths[0]
      const st = await fs.stat(file)
      if (st.size > 5 * 1024 * 1024) throw new UserError('Imagem grande demais', 'A imagem precisa ter até 5 MB.')
      return { path: file, url: pathToFileURL(file).href }
    },
    async importMrpack(h, file) {
      let chosen = file ?? null
      if (chosen == null) {
        const res = await remote.dialog.showOpenDialog(remote.getCurrentWindow(), {
          title: t('Escolha um modpack (.mrpack)'),
          properties: ['openFile'],
          filters: [{ name: 'Modrinth', extensions: ['mrpack'] }],
        })
        if (res.canceled || res.filePaths.length === 0) return null
        chosen = res.filePaths[0]
      }
      try {
        const i = await Mrpack.importFile(dataDir(), chosen, { onStatus: (s: string) => h.onStatus(t(s)), onProgress: (p: any) => h.onProgress(p.percent ?? 0) })
        await loadInstances()
        return i.id as string
      } catch (err) {
        throw instanceError(err, 'Não foi possível importar o modpack')
      }
    },
    async installModpack(projectId, h) {
      try {
        const i = await Mrpack.installFromModrinth(dataDir(), projectId, { onStatus: (s: string) => h.onStatus(s.startsWith('Baixando ') && !s.startsWith('Baixando os') ? s : t(s)), onProgress: (p: any) => h.onProgress(p.percent ?? 0) })
        await loadInstances()
        return i.id as string
      } catch (err) {
        throw instanceError(err, 'Não foi possível instalar o modpack')
      }
    },
    // A 5.x não instala modpack do CurseForge: nada fica pendente.
    modpackVersions: async () => [],
    instanceVersions: async () => ({ versions: [], installed: '', update: null, backup: null, switching: false }),
    switchModpack: async () => {
      throw new UserError('Não foi possível trocar a versão', 'Disponível só no 6.0')
    },
    revertModpack: async () => {
      throw new UserError('Não foi possível trocar a versão', 'Disponível só no 6.0')
    },
    modpackMissing: async () => [],
    takeDownloads: async () => [],
    cancelModpack: async () => undefined,
    pendingModpacks: async () => [],
    async exportMrpack(id, versionId) {
      const i = inst(id)
      const res = await remote.dialog.showSaveDialog(remote.getCurrentWindow(), {
        title: t('Exportar modpack'),
        defaultPath: `${i.name.replace(/[<>:"/\\|?*]/g, '')}-${versionId}.mrpack`,
        filters: [{ name: 'Modrinth', extensions: ['mrpack'] }],
      })
      if (res.canceled || !res.filePath) return null
      try {
        await Mrpack.exportFile(dataDir(), id, res.filePath, { versionId })
        return res.filePath as string
      } catch (err) {
        throw instanceError(err, 'Não foi possível exportar o modpack')
      }
    },
    instanceSettings(id) {
      return mapInstanceSettings(inst(id))
    },
    // A 5.x não conta o tempo dos servidores oficiais.
    playTimeMs: (id) => (instCache.some((x) => x.id === id) ? mapInstanceSettings(inst(id)).playTimeMs : 0),
    async updateInstance(id, patch) {
      if ((patch.mcVersion !== undefined || patch.loader !== undefined || patch.loaderVersion !== undefined) && selectedInstance === id && (LaunchService.isBusy() || LaunchService.isRunning())) {
        throw new UserError('Jogo aberto', 'Feche o jogo antes de trocar a versão.')
      }
      try {
        await Instancias.update(dataDir(), id, patch)
        await loadInstances()
      } catch (err) {
        throw instanceError(err, 'Não foi possível salvar')
      }
    },
    async setInstanceIcon(id, file) {
      try {
        await Instancias.setIcon(dataDir(), id, file)
        await loadInstances()
      } catch (err) {
        throw instanceError(err, 'Não foi possível trocar a imagem')
      }
    },
    async clearInstanceIcon(id) {
      await Instancias.clearIcon(dataDir(), id)
      await loadInstances()
    },
    async duplicateInstance(id) {
      try {
        const copy = await Instancias.duplicate(dataDir(), id)
        await loadInstances()
        return copy.id as string
      } catch (err) {
        throw instanceError(err, 'Não foi possível duplicar')
      }
    },
    async removeInstance(id) {
      if (selectedInstance === id && (LaunchService.isBusy() || LaunchService.isRunning())) throw new UserError('Jogo aberto', 'Feche o jogo antes de excluir o modpack.')
      const dir = Instancias.dir(dataDir(), id)
      const res = await ipcRenderer.invoke(SHELL_OPCODE.TRASH_ITEM, dir)
      if (!res.result) await fs.remove(dir)
      if (selectedInstance === id) setSelectedInstance(null)
      await loadInstances()
    },
    async worlds(id) {
      const dir = path.join(Instancias.gameDir(dataDir(), id), 'saves')
      try {
        const names: string[] = await fs.readdir(dir)
        const out = []
        for (const n of names) {
          const p = path.join(dir, n)
          const st = await fs.stat(p)
          if (!st.isDirectory()) continue
          const icon = path.join(p, 'icon.png')
          out.push({ folder: n, lastPlayed: st.mtimeMs, iconUrl: (await fs.pathExists(icon)) ? `${pathToFileURL(icon).href}?v=${st.mtimeMs}` : null })
        }
        return out.sort((a, b) => b.lastPlayed - a.lastPlayed)
      } catch {
        return []
      }
    },
    async removeWorld(id, folder) {
      if (path.basename(folder) !== folder) return
      const p = path.join(Instancias.gameDir(dataDir(), id), 'saves', folder)
      const res = await ipcRenderer.invoke(SHELL_OPCODE.TRASH_ITEM, p)
      if (!res.result) throw new UserError('Não foi possível excluir o mundo', 'Feche o jogo e tente de novo.')
    },
    async listFiles(id, rel) {
      const root = Instancias.gameDir(dataDir(), id)
      const dir = path.resolve(root, ...rel.split('/').filter(Boolean))
      if (dir !== path.resolve(root) && !dir.startsWith(path.resolve(root) + path.sep)) return []
      try {
        const names: string[] = await fs.readdir(dir)
        const out = await Promise.all(
          names.map(async (n) => {
            const st = await fs.stat(path.join(dir, n))
            return { name: n, dir: st.isDirectory(), size: st.isDirectory() ? 0 : st.size, modified: st.mtimeMs }
          }),
        )
        return out.sort((a, b) => Number(b.dir) - Number(a.dir) || a.name.localeCompare(b.name))
      } catch {
        return []
      }
    },
    openInstancePath(id, rel) {
      const root = Instancias.gameDir(dataDir(), id)
      const p = path.resolve(root, ...rel.split('/').filter(Boolean))
      if (p !== path.resolve(root) && !p.startsWith(path.resolve(root) + path.sep)) return
      fs.ensureDir(root).then(() => shell.openPath(p))
    },
    async uploadContent(serverId, profileId, type) {
      const ext = type === 'mod' ? ['jar'] : ['zip']
      const res = await remote.dialog.showOpenDialog(remote.getCurrentWindow(), {
        title: t('Escolha os arquivos'),
        properties: ['openFile', 'multiSelections'],
        filters: [{ name: type === 'mod' ? 'Mods' : type === 'shader' ? 'Shaders' : 'Resource packs', extensions: ext }],
      })
      if (res.canceled || res.filePaths.length === 0) return 0
      return copyContent(gameDir(serverId, profileId), type, res.filePaths)
    },
    addContentFiles(serverId, profileId, type, files) {
      return copyContent(gameDir(serverId, profileId), type, files)
    },

    launcherSettings(): LauncherSettings {
      return {
        discordPresence: ConfigManager.getDiscordPresence(),
        allowPrerelease: ConfigManager.getAllowPrerelease(),
        autoConnect: ConfigManager.getAutoConnect(),
        launcherOnPlay: ConfigManager.getLauncherOnPlay(),
        dataDirectory: ConfigManager.getDataDirectory(),
        // A 5.x não baixa em segundo plano.
        backgroundUpdates: false,
        shareLogWarned: false,
        allowMultipleGames: false,
      }
    },
    setLauncherSetting(key, value) {
      if (key === 'discordPresence') {
        ConfigManager.setDiscordPresence(value)
        LaunchService.updateLauncherPresence()
      } else if (key === 'allowPrerelease') {
        ConfigManager.setAllowPrerelease(value)
        if (!isDev) ipcRenderer.send('autoUpdateAction', 'allowPrereleaseChange', value)
      } else if (key === 'autoConnect') {
        ConfigManager.setAutoConnect(value)
      } else if (key === 'launcherOnPlay') {
        ConfigManager.setLauncherOnPlay(value)
      }
      ConfigManager.save()
    },
    profileSettings(serverId, profileId): ProfileSettings {
      const s = server(serverId)
      const key = configKey(serverId, profileId)
      ConfigManager.ensureJavaConfig(key, s.effectiveJavaOptions, s.rawServer.javaOptions?.ram)
      const exec = ConfigManager.getJavaExecutable(key)
      return { javaPath: ConfigManager.isManagedJava(exec) ? exec : null, javaSupported: s.effectiveJavaOptions?.supported ?? '' }
    },
    gameSettings(): GameSettings {
      const servers = (distro?.servers ?? []).filter((s: any) => s.rawServer.id !== 'SELECT' && s.rawServer.mobile == null)
      const b = GameSettingsCore.ramBounds(servers, ConfigManager)
      const current = ConfigManager.getGlobalMaxRAM()
      // Sem valor global ainda: mostra o que o servidor selecionado usa hoje.
      const selected = ConfigManager.getSelectedServer()
      const fallback = selected ? GameSettingsCore.parseRam(ConfigManager.getJavaConfigKeys().includes(selected) ? ConfigManager.getMaxRAM(selected) : null, b.recommended) : b.recommended
      return {
        maxRamGB: Math.min(b.max, Math.max(b.min, current ?? fallback)),
        ramMinGB: b.min,
        ramMaxGB: b.max,
        ramRecommendedGB: b.recommended,
        systemRamGB: b.system,
        width: ConfigManager.getGameWidth(),
        height: ConfigManager.getGameHeight(),
        fullscreen: ConfigManager.getFullscreen(),
        // A 5.x não tem predefinições: tudo é Personalizado.
        performancePreset: 'custom',
        suggestedPreset: 'custom',
      }
    },
    async setPerformancePreset() {
      return this.gameSettings()
    },
    setGameSetting(key, value) {
      if (key === 'maxRamGB') ConfigManager.setGlobalMaxRAM(Number(value))
      else if (key === 'width' && ConfigManager.validateGameWidth(Number(value))) ConfigManager.setGameWidth(Number(value))
      else if (key === 'height' && ConfigManager.validateGameHeight(Number(value))) ConfigManager.setGameHeight(Number(value))
      else if (key === 'fullscreen') ConfigManager.setFullscreen(Boolean(value))
      if (distro) GameSettingsCore.apply(distro, ConfigManager, ProfileManager)
      ConfigManager.save()
    },
    language() {
      return ConfigManager.getLanguage()
    },
    setLanguage(lang) {
      ConfigManager.setLanguage(lang)
      ConfigManager.save()
    },
    openDataFolder() {
      shell.openPath(ConfigManager.getDataDirectory())
    },

    async serverStatus(serverId) {
      const s = distro?.getServerById(serverId)
      if (s == null || !s.hostname) return null
      try {
        const started = performance.now()
        const st = await getServerStatus(47, s.hostname, s.port)
        return { online: st.players.online, max: st.players.max, pingMs: Math.round(performance.now() - started) }
      } catch {
        return null
      }
    },
    // A 5.x só tem o ping.
    siteStatus: async () => [],
    async news(): Promise<Article[] | null> {
      return News.fetchNews(distro?.rawDistribution?.rss)
    },

    async skinProfile() {
      try {
        return (await Skins.getProfile(await mcToken())) as SkinProfile
      } catch (err) {
        throw asUserError(err, 'Skins indisponíveis')
      }
    },
    async uploadSkin(dataUrl, variant) {
      try {
        return (await Skins.uploadSkin(await mcToken(), dataUrlToBuffer(dataUrl), variant)) as SkinProfile
      } catch (err) {
        throw asUserError(err, 'Não foi possível aplicar a skin')
      }
    },
    async resetSkin() {
      try {
        return (await Skins.resetSkin(await mcToken())) as SkinProfile
      } catch (err) {
        throw asUserError(err, 'Não foi possível voltar à skin padrão')
      }
    },
    async setCape(capeId) {
      try {
        return (await Skins.setCape(await mcToken(), capeId)) as SkinProfile
      } catch (err) {
        throw asUserError(err, 'Não foi possível trocar a capa')
      }
    },
    async skinLibrary() {
      const list = await Skins.listLibrary(ConfigManager.getDataDirectory())
      const out: LibrarySkin[] = []
      for (const e of list) {
        try {
          out.push(await libraryEntry(e))
        } catch {
          // Arquivo sumiu: some da lista.
        }
      }
      return out
    },
    async addSkinFromFile() {
      const res = await remote.dialog.showOpenDialog(remote.getCurrentWindow(), {
        title: 'Escolha uma skin (.png 64×64)',
        properties: ['openFile'],
        filters: [{ name: 'Skin', extensions: ['png'] }],
      })
      if (res.canceled || res.filePaths.length === 0) return null
      try {
        const file = res.filePaths[0]
        const buf = await fs.readFile(file)
        const e = await Skins.addToLibrary(ConfigManager.getDataDirectory(), buf, { name: path.basename(file, '.png'), variant: 'classic' })
        return await libraryEntry(e)
      } catch (err) {
        throw asUserError(err, 'Não foi possível adicionar a skin')
      }
    },
    async addSkinFromCurrent(name) {
      try {
        const p = await Skins.getProfile(await mcToken())
        if (p.skin == null) return null
        const buf = await Skins.downloadTexture(p.skin.url)
        const e = await Skins.addToLibrary(ConfigManager.getDataDirectory(), buf, { name, variant: p.skin.variant })
        return await libraryEntry(e)
      } catch (err) {
        throw asUserError(err, 'Não foi possível salvar a skin')
      }
    },
    async renameLibrarySkin(id, name) {
      await Skins.updateLibraryEntry(ConfigManager.getDataDirectory(), id, { name })
    },
    async removeLibrarySkin(id) {
      await Skins.removeFromLibrary(ConfigManager.getDataDirectory(), id)
    },
    async applyLibrarySkin(id, variant) {
      try {
        const { buf } = await Skins.readLibrarySkin(ConfigManager.getDataDirectory(), id)
        await Skins.updateLibraryEntry(ConfigManager.getDataDirectory(), id, { variant })
        return (await Skins.uploadSkin(await mcToken(), buf, variant)) as SkinProfile
      } catch (err) {
        throw asUserError(err, 'Não foi possível aplicar a skin')
      }
    },

    async pollFeed(): Promise<FeedItem[]> {
      try {
        const res = await Notifications.fetchFeed({ etag: feedEtag })
        if (res.changed) {
          feedCache = res.feed
          feedEtag = res.etag
          ConfigManager.setNotificationsSeen(Notifications.pruneSeen(ConfigManager.getNotificationsSeen(), res.feed))
          ConfigManager.save()
        }
        if (res.clock) feedClock = res.clock
      } catch {
        // Sem feed agora: mostra o que já tinha.
      }
      if (feedCache == null || feedClock == null) return []
      const items = Notifications.pendingItems(feedCache, {
        serverId: ConfigManager.getSelectedServer(),
        seen: new Set(ConfigManager.getNotificationsSeen()),
        feedNowMs: Notifications.feedClock(feedClock),
      })
      return items.map((i: any) => ({
        id: i.id,
        type: i.type,
        title: i.title,
        body: i.body,
        link: i.link,
        highlight: i.highlight,
        image: i.image,
        sticky: i.sticky,
        startsAtMs: i.startsAtMs,
      }))
    },
    markFeedSeen(ids) {
      const seen = new Set<string>(ConfigManager.getNotificationsSeen())
      ids.forEach((id) => seen.add(id))
      ConfigManager.setNotificationsSeen([...seen])
      ConfigManager.save()
    },
    onUpdate(cb: (e: UpdateEvent) => void) {
      ipcRenderer.on('autoUpdateNotification', (_e: unknown, arg: string, info: any) => {
        switch (arg) {
          case 'ready':
            ipcRenderer.send('autoUpdateAction', 'checkForUpdate')
            setInterval(() => ipcRenderer.send('autoUpdateAction', 'checkForUpdate'), 30 * 60 * 1000)
            break
          case 'checking-for-update':
            cb({ kind: 'checking' })
            break
          case 'update-available':
            cb({ kind: 'available', version: info?.version ?? '' })
            break
          case 'download-progress':
            cb({ kind: 'progress', percent: Math.round(info?.percent ?? 0) })
            break
          case 'update-downloaded':
            cb({ kind: 'ready', version: info?.version ?? '' })
            break
          case 'update-not-available':
            cb({ kind: 'none' })
            break
          case 'realerror':
            cb({ kind: 'error', message: 'Não foi possível verificar atualizações.' })
            break
        }
      })
    },
    checkForUpdate() {
      if (isDev) return
      ipcRenderer.send('autoUpdateAction', 'checkForUpdate')
    },
    checkForUpdateNow() {
      if (isDev) return Promise.resolve('none' as const)
      return new Promise<'none' | 'update' | 'error'>((resolve) => {
        const results: Record<string, 'none' | 'update' | 'error'> = {
          'update-not-available': 'none',
          'update-available': 'update',
          'update-downloaded': 'update',
          realerror: 'error',
        }
        const done = (r: 'none' | 'update' | 'error') => {
          clearTimeout(timer)
          ipcRenderer.removeListener('autoUpdateNotification', listener)
          resolve(r)
        }
        const listener = (_e: unknown, arg: string) => {
          if (arg in results) done(results[arg])
        }
        const timer = setTimeout(() => done('error'), 10_000)
        ipcRenderer.on('autoUpdateNotification', listener)
        ipcRenderer.send('autoUpdateAction', 'checkForUpdate')
      })
    },
    downloadUpdate() {
      if (isDev) return
      ipcRenderer.send('autoUpdateAction', 'downloadUpdate')
    },
    installUpdate() {
      if (LaunchService.isBusy() || LaunchService.isRunning()) {
        throw new UserError('Jogo aberto', 'Feche o jogo antes de instalar a atualização.')
      }
      ipcRenderer.send('autoUpdateAction', 'installUpdateNow')
    },
    async changelog(): Promise<ChangelogRelease | null> {
      try {
        const log = await Changelog.fetchChangelog()
        const rel = Changelog.findRelease(log, remote.app.getVersion())
        if (rel == null) return null
        return { version: rel.version, title: rel.title, blocks: Changelog.noteBlocks(rel.notes), publishedAt: rel.publishedAt }
      } catch {
        return null
      }
    },
    shareLog: async () => {
      throw new UserError('Não disponível', 'Compartilhar log só existe no launcher 6.0.')
    },
    betaInvite() {
      return ipcRenderer.invoke('tauriBeta:check').catch(() => null)
    },
    async installBeta(onProgress) {
      const listener = (_e: unknown, p: number) => onProgress(p)
      ipcRenderer.on('tauriBeta:progress', listener)
      try {
        const res = await ipcRenderer.invoke('tauriBeta:install')
        if (res?.error) throw new Error(res.error)
      } finally {
        ipcRenderer.removeListener('tauriBeta:progress', listener)
      }
    },
    async helpLink() {
      return null
    },
    openExternal(url) {
      try {
        const u = new URL(url)
        if (u.protocol === 'https:' || u.protocol === 'http:') shell.openExternal(u.href)
      } catch {
        // Endereço inválido: ignora.
      }
    },
    toggleMaximize() {
      ipcRenderer.send(WINDOW_OPCODE.TOGGLE_MAXIMIZE)
    },
    onWindowMaximized(cb) {
      cb(remote.getCurrentWindow().isMaximized())
      ipcRenderer.on(WINDOW_OPCODE.MAXIMIZED_CHANGED, (_e: unknown, maximized: boolean) => {
        // Lembra o estado para a próxima vez que o launcher abrir.
        ConfigManager.setLauncherMaximized(maximized)
        ConfigManager.save()
        cb(maximized)
      })
    },
    showFile(file) {
      shell.showItemInFolder(file)
    },
    windowMinimize() {
      remote.getCurrentWindow().minimize()
    },
    windowClose() {
      remote.getCurrentWindow().close()
    },
  }
}
