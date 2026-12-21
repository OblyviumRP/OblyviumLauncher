// Implementação simulada do Backend: roda no navegador (npm run ui:dev) sem Electron.
// Os dados ficam só em memória e servem para desenvolver e revisar a interface.
import {
  UserError,
  type AccountInfo,
  type Backend,
  type ContentFile,
  type ContentType,
  type GameSettings,
  type InstanceSettings,
  type LaunchHandlers,
  type LauncherSettings,
  type LibrarySkin,
  type PackMod,
  type ProfileInfo,
  type ProfileSettings,
  type SearchHit,
  type ServerInfo,
  type SkinProfile,
} from './types'

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms))
/** O download depois das boas-vindas já rodou: o Início para de mostrar "Falta baixar". */
let prefetched = false
const uid = () => Math.random().toString(16).slice(2, 10)

const servers: ServerInfo[] = [
  {
    id: 'oblyvium-rp',
    name: 'Oblyvium RP',
    description: 'Servidor de roleplay medieval com magia, guildas e economia própria.',
    mcVersion: '1.20.1',
    version: '3.4.0',
    loader: 'Forge',
    icon: null,
    background: null,
    address: 'jogar.oblyvium.com.br',
    main: true,
    scene: 'arcane',
    packModCount: 6,
    group: 'OpenGL',
    kind: 'official',
  },
  {
    id: 'oblyvium-rp-vulkan',
    name: 'Oblyvium RP (Vulkan)',
    description: 'O mesmo servidor com o renderizador Vulkan, para placas de vídeo mais novas.',
    mcVersion: '1.20.1',
    version: '3.4.0',
    loader: 'Forge',
    icon: null,
    background: null,
    address: 'jogar.oblyvium.com.br',
    main: false,
    scene: 'tide',
    packModCount: 7,
    group: 'Vulkan',
    kind: 'official',
  },
  {
    id: 'oblyvium-eventos',
    name: 'Eventos',
    description: 'Mapas de evento e minigames da staff.',
    mcVersion: '1.21.1',
    version: '1.2.0',
    loader: 'Fabric',
    icon: null,
    background: null,
    address: 'eventos.oblyvium.com.br',
    main: false,
    scene: 'ember',
    packModCount: 2,
    group: 'OpenGL',
    kind: 'official',
  },
]

const profiles: Record<string, ProfileInfo[]> = {
  'oblyvium-rp': [
    { id: 'padrao', name: 'Padrão', icon: 'espada', created: null, isDefault: true },
    { id: 'a1b2c3d4', name: 'Shaders', icon: 'coroa', created: '2026-09-02T12:00:00Z', isDefault: false },
  ],
  'oblyvium-eventos': [{ id: 'padrao', name: 'Padrão', icon: 'espada', created: null, isDefault: true }],
  'oblyvium-rp-vulkan': [{ id: 'padrao', name: 'Padrão', icon: 'espada', created: null, isDefault: true }],
}
const selectedProfile: Record<string, string> = { 'oblyvium-rp': 'padrao', 'oblyvium-eventos': 'padrao', 'oblyvium-rp-vulkan': 'padrao' }
let selectedServer = 'oblyvium-rp'

const instSettings: Record<string, InstanceSettings> = {}

function addMockInstance(name: string, mcVersion: string, loader: InstanceSettings['loader'], loaderVersion: string | null, icon: string | null = null) {
  const id = `inst-${uid()}`
  servers.push({ id, name, description: '', mcVersion, version: loaderVersion ?? '', loader: loader === 'vanilla' ? 'Vanilla' : loader === 'fabric' ? 'Fabric' : loader === 'neoforge' ? 'NeoForge' : 'Forge', icon, background: null, address: null, main: false, scene: 'grove', packModCount: 0, group: 'OpenGL', kind: 'instance' })
  profiles[id] = [{ id: 'padrao', name, icon: 'espada', created: null, isDefault: true }]
  selectedProfile[id] = 'padrao'
  instSettings[id] = { mcVersion, loader, loaderVersion, ramMb: null, jvmArgs: '', javaPath: null, width: null, height: null, fullscreen: false, playTimeMs: 0, lastPlayed: null, created: new Date().toISOString(), source: null }
  return id
}
addMockInstance('PvP', '1.21.1', 'fabric', '0.16.9')
addMockInstance('Skyblock', '1.20.1', 'forge', '47.4.29')

let accounts: AccountInfo[] = []
let selectedAccount: string | null = null

const settings: LauncherSettings = {
  discordPresence: true,
  allowPrerelease: false,
  autoConnect: true,
  launcherOnPlay: 'tray',
  dataDirectory: '~/.oblyviumlauncher',
  backgroundUpdates: true,
  shareLogWarned: false,
  allowMultipleGames: false,
}
const game: GameSettings = { maxRamGB: 6, ramMinGB: 3, ramMaxGB: 12, ramRecommendedGB: 6, systemRamGB: 16, width: 1280, height: 720, fullscreen: false, performancePreset: 'custom', suggestedPreset: 'balanced' }
const PRESET_RAM_GB = { light: 3, balanced: 4, high: 6 } as const
const profileSettings: Record<string, ProfileSettings> = {}
function ps(key: string): ProfileSettings {
  profileSettings[key] ??= { javaPath: null, javaSupported: '>=17.x' }
  return profileSettings[key]
}
let lang: string | null = null
try {
  lang = localStorage.getItem('oblyvium-lang')
} catch {
  // Sem localStorage: segue o idioma do navegador.
}

const content: Record<string, ContentFile[]> = {}
function files(key: string, type: ContentType): ContentFile[] {
  const k = `${key}|${type}`
  if (content[k] == null) {
    content[k] =
      type === 'mod'
        ? [
            { fileName: 'sodium-0.5.11.jar', type, enabled: true, title: 'Sodium', projectId: 'AANobbMI', iconUrl: null, version: '0.5.11', update: { id: 'v2', number: '0.5.13' } },
            { fileName: 'iris-1.7.3.jar', type, enabled: true, title: 'Iris Shaders', projectId: 'YL57xq9U', iconUrl: null, version: '1.7.3', update: null },
            { fileName: 'minimapa.jar.disabled', type, enabled: false, title: 'minimapa', projectId: null, iconUrl: null, version: null, update: null },
          ]
        : type === 'shader'
          ? [{ fileName: 'ComplementaryReimagined.zip', type, enabled: true, title: 'Complementary Reimagined', projectId: 'HVnmMxH1', iconUrl: null, version: 'r5.2', update: null }]
          : []
  }
  return content[k]
}

const packMods: Record<string, PackMod[]> = {}
function pack(key: string): PackMod[] {
  packMods[key] ??= [
    { id: 'jei', path: ['jei'], name: 'Just Enough Items', version: '15.2.0', required: true, enabled: true, available: true, children: [] },
    { id: 'jm', path: ['jm'], name: 'JourneyMap', version: '5.9.8', required: false, enabled: true, available: true, children: [] },
    {
      id: 'emotes',
      path: ['emotes'],
      name: 'Emotecraft',
      version: '2.2.7',
      required: false,
      enabled: false,
      available: true,
      children: [{ id: 'emotes-extra', path: ['emotes', 'emotes-extra'], name: 'Pacote de emotes extra', version: '1.0', required: false, enabled: true, available: true, children: [] }],
    },
  ]
  return packMods[key]
}

const hits: SearchHit[] = [
  ['Sodium', 'jellysquid3', 'Motor de renderização moderno que aumenta muito o FPS.', 41_000_000],
  ['Iris Shaders', 'coderbot', 'Suporte a shaders compatível com Sodium.', 29_000_000],
  ['Mod Menu', 'Prospector', 'Lista os mods instalados e abre as configurações.', 22_000_000],
  ['Xaero’s Minimap', 'xaero96', 'Minimapa leve com waypoints.', 18_000_000],
  ['Faithful 32x', 'Faithful Resource Pack', 'Texturas clássicas com o dobro de resolução.', 9_000_000],
  ['Complementary Reimagined', 'EminGT', 'Shader bonito e leve, fiel ao estilo do jogo.', 7_000_000],
].map(([title, author, description, downloads], i) => ({
  id: `p${i}`,
  slug: String(title).toLowerCase().replace(/[^a-z0-9]+/g, '-'),
  title: String(title),
  author: String(author),
  description: String(description),
  iconUrl: null,
  downloads: Number(downloads),
  follows: Math.round(Number(downloads) / 400),
  updated: '2026-10-01T10:00:00Z',
  categories: ['optimization'],
  installed: false,
}))
const installed = new Set<string>()

let skin: SkinProfile = { skin: null, capes: [{ id: 'c1', alias: 'Migrator', url: '', active: false }] }
const library: LibrarySkin[] = []

/** Jogos abertos pelo alvo, como o `games` do Rust. */
const running = new Map<string, () => void>()
let maximized = false
const maximizedListeners: ((maximized: boolean) => void)[] = []

function key(serverId: string, profileId: string) {
  return profileId === 'padrao' ? serverId : `${serverId}@${profileId}`
}

export function createMockBackend(): Backend {
  return {
    kind: 'mock',
    appVersion: '3.0.1',
    isDev: true,

    async boot() {
      await wait(400)
      return { ok: true, firstLaunch: accounts.length === 0 }
    },
    async refreshDistribution() {
      await wait(300)
    },

    servers: () => servers,
    selectedServerId: () => selectedServer,
    selectServer(id) {
      selectedServer = id
    },
    profiles: (serverId) => profiles[serverId] ?? [],
    selectedProfileId: (serverId) => selectedProfile[serverId] ?? 'padrao',
    selectProfile(serverId, profileId) {
      if (running) throw new UserError('Jogo aberto', 'Troque de perfil depois de fechar o jogo.')
      selectedProfile[serverId] = profileId
    },
    updateProfile(serverId, profileId, o) {
      const p = profiles[serverId].find((x) => x.id === profileId)
      if (p) Object.assign(p, o)
    },
    async removeProfile(serverId, profileId) {
      profiles[serverId] = profiles[serverId].filter((p) => p.id !== profileId)
      if (selectedProfile[serverId] === profileId) selectedProfile[serverId] = 'padrao'
    },
    profileIcons: () =>
      ['espada', 'escudo', 'machado', 'arco', 'picareta', 'livro', 'pocao', 'coroa'].map((name) => ({
        name,
        label: name,
        svg: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6"><circle cx="12" cy="12" r="7"/></svg>`,
      })),
    validateProfileName: (name) => (name.trim().length >= 1 && name.trim().length <= 32 ? null : 'Use de 1 a 32 caracteres.'),

    accounts: () => accounts,
    selectedAccountId: () => selectedAccount,
    selectAccount(id) {
      selectedAccount = id
    },
    validateSelectedAccount: async () => true,
    async loginMicrosoft() {
      await wait(900)
      const a: AccountInfo = { id: uid(), name: 'Aventureira', kind: 'microsoft' }
      accounts = [...accounts, a]
      selectedAccount = a.id
      return a
    },
    async loginOffline(name) {
      if (!/^[a-zA-Z0-9_]{3,16}$/.test(name)) throw new UserError('Nome inválido', 'Use de 3 a 16 letras, números ou _.')
      const a: AccountInfo = { id: uid(), name, kind: 'offline' }
      accounts = [...accounts, a]
      selectedAccount = a.id
      return a
    },
    async logout(id) {
      accounts = accounts.filter((a) => a.id !== id)
      if (selectedAccount === id) selectedAccount = accounts[0]?.id ?? null
      return true
    },

    async launch(h: LaunchHandlers) {
      const target = selectedServer
      if (running.has(target)) throw new UserError('Jogo aberto', 'Esse modpack já está aberto.')
      if (running.size > 0 && !settings.allowMultipleGames) return false
      if (selectedAccount == null) throw new UserError('Não foi possível abrir o jogo', 'Entre em uma conta antes de jogar.')
      let stopped = false
      running.set(target, () => (stopped = true))
      h.onStatus('Verificando arquivos…')
      for (let p = 0; p <= 100; p += 10) {
        await wait(120)
        h.onProgress({ phase: p < 50 ? 'verify' : 'download', percent: p })
      }
      h.onStatus('Abrindo o jogo…')
      const lines = ['[main/INFO]: Loading Minecraft 1.20.1 with Forge 47.3.0', '[main/WARN]: Mod emotecraft recomenda playeranimator', '[Render thread/INFO]: Setting user: Aventureira', '[Render thread/INFO]: Sound engine started']
      for (const line of lines) {
        await wait(150)
        h.onLog({ stream: 'stdout', line })
      }
      h.onStarted()
      void (async () => {
        while (!stopped) {
          await wait(1500)
          if (!stopped) h.onLog({ stream: 'stdout', line: `[Server thread/INFO]: Autosave ${new Date().toLocaleTimeString('pt-BR')}` })
        }
        running.delete(target)
        h.onExit({ code: 0, started: true, crashReport: null })
      })()
      return true
    },
    async prepareCrashReport() {
      // O jogo de mentira sempre sai com código 0, então o que aparece é o relatório de queda.
      return {
        serverId: 'oblyvium-26.3',
        code: 0,
        drops: ['[23:40:10] Timed out'],
        files: [
          { name: 'queda.txt', content: 'Description: Queda do servidor\n[23:40:10] Timed out\n' },
          { name: 'latest.log', content: '[main/INFO]: Loading Minecraft 26.3\n[23:40:10] [Render thread/WARN]: Client disconnected with reason: Timed out' },
        ],
        system: { os: 'Windows 11 Pro 10.0.26300 (x64)', java: '25.0.1', totalRamMb: 16384, maxRamMb: 6144, mods: ['fabric-api 0.130.0', 'sodium 0.7.0'], gpus: [{ name: 'NVIDIA GeForce RTX 3060', vendor: 'NVIDIA', driver: '32.0.15.6094' }] },
      }
    },
    async prepareLaunchFailureReport() {
      return null
    },
    async pendingCrashReport() {
      return null
    },
    async dismissCrashReport() {},
    async memoryWarning() {
      return null
    },
    async vulkanProblem() {
      return null
    },
    async sendCrashReport() {
      await wait(600)
    },
    stop(target) {
      if (target) running.get(target)?.()
    },
    // O mock some junto com a tela: depois de um reload não há jogo aberto.
    async openGames() {
      return []
    },
    async preparingTarget() {
      return null
    },
    async reattachGame() {
      return null
    },
    async prefetchServer(_serverId, onProgress) {
      const total = 850 * 1024 * 1024
      for (let p = 0; p <= 100; p += 5) {
        await wait(300)
        onProgress({ phase: 'download', percent: p, done: (total * p) / 100, total, speed: 4.2 * 1024 * 1024 })
      }
      prefetched = true
      return true
    },
    async missingDownload() {
      return prefetched ? 0 : 850 * 1024 * 1024
    },
    async verifyFiles(h) {
      h.onStatus('Verificando arquivos…')
      for (let p = 0; p <= 100; p += 20) {
        await wait(150)
        h.onProgress({ phase: 'verify', percent: p })
      }
      return true
    },

    async listContent(serverId, profileId, type) {
      await wait(250)
      return [...files(key(serverId, profileId), type)]
    },
    async setContentEnabled(serverId, profileId, type, fileName, enabled) {
      const list = files(key(serverId, profileId), type)
      for (const f of list) {
        if (f.fileName === fileName) {
          f.enabled = enabled
          if (type === 'mod') f.fileName = enabled ? f.fileName.replace(/\.disabled$/, '') : `${f.fileName}.disabled`
        } else if (type === 'shader' && enabled) f.enabled = false
      }
    },
    async removeContent(serverId, profileId, type, fileName) {
      const k = key(serverId, profileId)
      content[`${k}|${type}`] = files(k, type).filter((f) => f.fileName !== fileName)
    },
    async updateContent(serverId, profileId, type, fileName) {
      await wait(500)
      const f = files(key(serverId, profileId), type).find((x) => x.fileName === fileName)
      if (f?.update) {
        f.version = f.update.number
        f.update = null
      }
    },
    openContentFolder() {},
    packMods: (serverId, profileId) => pack(key(serverId, profileId)),
    setPackModEnabled(serverId, profileId, path, enabled) {
      let list = pack(key(serverId, profileId))
      for (let i = 0; i < path.length; i++) {
        const m = list.find((x) => x.id === path[i])
        if (!m) return
        if (i === path.length - 1) m.enabled = enabled
        list = m.children
      }
    },
    screenshots: async () => [],
    latestLog: async () => '[12:00:00] [main/INFO]: Nenhum log real no modo de desenvolvimento.',
    openGameFolder() {},

    categories: async (type, source) => (source === 'curseforge' ? [] : type === 'mod' ? ['adventure', 'decoration', 'magic', 'optimization', 'storage', 'utility'] : ['realistic', 'vanilla-like', 'cartoon']),
    async search(o) {
      await wait(300)
      const q = o.query.toLowerCase()
      const list = hits.filter((h) => !q || h.title.toLowerCase().includes(q)).map((h) => ({ ...h, installed: installed.has(h.id) }))
      return { hits: list, total: list.length, pageSize: 20 }
    },
    async project(id) {
      await wait(300)
      const h = hits.find((x) => x.id === id || x.slug === id) ?? hits[0]
      return {
        ...h,
        bodyHtml: `<p>${h.description}</p><h2>Recursos</h2><ul><li>Compatível com o servidor</li><li>Instala na pasta do perfil</li></ul>`,
        gallery: [],
        license: 'LGPL-3.0',
        sourceUrl: null,
        source: 'modrinth',
        pageUrl: `https://modrinth.com/project/${h.slug}`,
        type: h.title.includes('Faithful') ? 'resourcepack' : h.title.includes('Complementary') ? 'shader' : 'mod',
        installed: installed.has(h.id),
        compatibleVersion: { id: 'v1', number: '1.0.0', date: '2026-10-01T10:00:00Z' },
      }
    },
    async install(projectId) {
      await wait(900)
      if (installed.has(projectId)) throw new UserError('Não foi possível instalar', 'Esse projeto já está no perfil.')
      installed.add(projectId)
    },

    launcherSettings: () => ({ ...settings }),
    setLauncherSetting(k, v) {
      settings[k] = v
    },
    profileSettings: (serverId, profileId) => ({ ...ps(key(serverId, profileId)) }),
    gameSettings: () => ({ ...game }),
    setGameSetting(k, v) {
      Object.assign(game, { [k]: v }, k === 'maxRamGB' ? { performancePreset: 'custom' } : {})
    },
    async setPerformancePreset(id) {
      game.performancePreset = id
      if (id !== 'custom') game.maxRamGB = PRESET_RAM_GB[id]
      return { ...game }
    },
    language: () => lang,
    setLanguage(l) {
      lang = l
      try {
        localStorage.setItem('oblyvium-lang', l)
      } catch {
        // Ignora: o idioma vale só nesta sessão.
      }
    },
    openDataFolder() {},

    serverStatus: async (id) => (id.startsWith('oblyvium-rp') ? { online: 87, max: 200, pingMs: 24 } : null),
    siteStatus: async () => [{ name: 'Oblyvium RP', state: 'online', unstable: false, message: null, expectedBackAt: null }],
    news: async () => [
      { title: 'Temporada 4: As Ruínas de Vel’Thar', link: 'https://oblyvium.com.br', date: '2026-10-20T18:00:00Z', author: 'Staff', summary: 'Nova região, três masmorras e o retorno das guildas mercantes.' },
      { title: 'Manutenção programada', link: null, date: '2026-10-15T12:00:00Z', author: 'Staff', summary: 'O servidor fica fora do ar das 3h às 5h para atualização do mapa.' },
    ],

    async skinProfile() {
      await wait(200)
      const acc = accounts.find((a) => a.id === selectedAccount)
      if (acc?.kind !== 'microsoft') throw new UserError('Skins indisponíveis', 'Skins só podem ser trocadas em contas Microsoft.')
      return skin
    },
    async uploadSkin(_dataUrl, variant) {
      await wait(500)
      skin = { ...skin, skin: { url: '', variant } }
      return skin
    },
    async resetSkin() {
      skin = { ...skin, skin: null }
      return skin
    },
    async setCape(capeId) {
      skin = { ...skin, capes: skin.capes.map((c) => ({ ...c, active: c.id === capeId })) }
      return skin
    },
    skinLibrary: async () => [...library],
    addSkinFromFile: async () => null,
    addSkinFromCurrent: async () => null,
    async renameLibrarySkin(id, name) {
      const s = library.find((x) => x.id === id)
      if (s) s.name = name
    },
    async removeLibrarySkin(id) {
      const i = library.findIndex((x) => x.id === id)
      if (i >= 0) library.splice(i, 1)
    },
    async applyLibrarySkin(_id, variant) {
      skin = { ...skin, skin: { url: '', variant } }
      return skin
    },

    pollFeed: async () => [],
    markFeedSeen() {},
    onUpdate() {},
    checkForUpdate() {},
    async checkForUpdateNow() {
      return 'none' as const
    },
    downloadUpdate() {},
    installUpdate() {},
    changelog: async () => null,
    betaInvite: async () => null,
    async installBeta() {},
    async helpLink() {
      return 'https://discord.gg/oblyvium'
    },
    openExternal(url) {
      window.open(url, '_blank', 'noopener')
    },
    shareLog: async () => 'https://mclo.gs/exemplo',
    toggleMaximize() {
      maximized = !maximized
      maximizedListeners.forEach((cb) => cb(maximized))
    },
    onWindowMaximized(cb) {
      maximizedListeners.push(cb)
    },
    showFile() {},
    reloadInstances: async () => undefined,
    exportAdditions: async () => null,
    pickAdditions: async () => null,
    describeAdditions: async () => ({ serverId: 'oblyvium-rp', serverName: 'Oblyvium RP', available: true, minecraft: '1.20.1', mcMismatch: false, counts: { mods: 2, resourcepacks: 1, shaders: 0, configs: 3, options: 0 } }),
    importAdditions: async (_file, h) => {
      h.onProgress(100)
      return 'oblyvium-rp'
    },
    async prepareLogReport(serverId) {
      return { serverId, code: 0, files: [{ name: 'latest.log', content: '[12:00:00] [main/INFO]: exemplo' }], system: { os: 'Windows 11', java: '25', totalRamMb: 16384, maxRamMb: 4096, mods: [], gpus: [] }, manual: true, logHash: 'x' }
    },
    pathForFile: () => '',
    gameVersions: async () => [
      { id: '26.3', type: 'release' },
      { id: '26.4-rc-1', type: 'snapshot' },
      { id: '1.21.1', type: 'release' },
      { id: '1.20.1', type: 'release' },
      { id: '1.12.2', type: 'release' },
    ],
    supportedVersions: async (loader) => (loader === 'vanilla' ? null : loader === 'forge' ? ['1.21.1', '1.20.1', '1.12.2'] : loader === 'neoforge' ? ['1.21.1', '1.20.1'] : ['26.3', '26.4-rc-1', '1.21.1', '1.20.1']),
    loaderVersions: async (loader) => (loader === 'fabric' ? [{ id: '0.20.1', stable: true }, { id: '0.20.0', stable: false }] : loader === 'forge' ? [{ id: '47.4.29', stable: false }] : loader === 'neoforge' ? [{ id: '21.1.228', stable: false }] : []),
    async createInstance(o) {
      await wait(300)
      return addMockInstance(o.name, o.mcVersion, o.loader, o.loaderVersion, o.iconPath)
    },
    pickImage: async () => null,
    importMrpack: async () => null,
    async installModpack(_projectId, h) {
      h.onStatus('Baixando os arquivos do modpack')
      for (let p = 0; p <= 100; p += 20) {
        h.onProgress(p)
        await wait(150)
      }
      return addMockInstance('Fabulously Optimized', '26.2', 'fabric', '0.20.1')
    },
    modpackVersions: async () => [],
    instanceVersions: async () => ({ versions: [], installed: '', update: null, backup: null, switching: false }),
    switchModpack: async () => [],
    revertModpack: async () => undefined,
    modpackMissing: async () => [],
    takeDownloads: async () => [],
    cancelModpack: async () => undefined,
    pendingModpacks: async () => [],
    exportMrpack: async () => null,
    instanceSettings: (id) => instSettings[id],
    playTimeMs: (id) => instSettings[id]?.playTimeMs ?? (id.length % 3) * 2_700_000,
    async updateInstance(id, patch) {
      const s = servers.find((x) => x.id === id)
      if (s && patch.name) s.name = patch.name
      const preset = patch.preset && patch.preset !== 'custom' ? { ramMb: PRESET_RAM_GB[patch.preset] * 1024, jvmArgs: '-XX:+UseG1GC' } : patch.ramMb !== undefined || patch.jvmArgs !== undefined ? { preset: null } : {}
      instSettings[id] = { ...instSettings[id], ...patch, ...preset }
    },
    setInstanceIcon: async () => undefined,
    clearInstanceIcon: async () => undefined,
    async duplicateInstance(id) {
      const s = servers.find((x) => x.id === id)!
      const st = instSettings[id]
      return addMockInstance(`${s.name} (cópia)`, st.mcVersion, st.loader, st.loaderVersion)
    },
    async removeInstance(id) {
      const i = servers.findIndex((x) => x.id === id)
      if (i >= 0) servers.splice(i, 1)
    },
    worlds: async () => [{ folder: 'Novo mundo', lastPlayed: Date.now() - 3600_000, iconUrl: null }],
    removeWorld: async () => undefined,
    listFiles: async (_id, rel) => (rel ? [{ name: 'exemplo.txt', dir: false, size: 1200, modified: Date.now() }] : [{ name: 'config', dir: true, size: 0, modified: Date.now() }, { name: 'mods', dir: true, size: 0, modified: Date.now() }, { name: 'options.txt', dir: false, size: 5300, modified: Date.now() }]),
    openInstancePath() {},
    uploadContent: async () => 0,
    addContentFiles: async (_s, _p, _t, files) => files.length,
    windowMinimize() {},
    windowClose() {},
  }
}
