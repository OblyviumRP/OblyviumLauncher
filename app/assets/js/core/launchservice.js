/**
 * The launch pipeline without any DOM: Java check, file verification and
 * download, then the game process. The interface (ui/) drives it through
 * callbacks.
 *
 * Renderer only (ConfigManager, ProfileManager and @electron/remote).
 */
const child_process = require('child_process')
const crypto = require('crypto')
const { EventEmitter } = require('events')
const fs = require('fs-extra')
const os = require('os')
const path = require('path')
const { ipcRenderer } = require('electron')
const { LoggerUtil } = require('helios-core')
const { validateLocalFile } = require('helios-core/common')
const { FullRepair, DistributionIndexProcessor, MojangIndexProcessor } = require('helios-core/dl')
const {
    validateSelectedJvm,
    ensureJavaDirIsRoot,
    javaExecFromRoot,
    DirectoryBasedJavaDiscoverer,
    resolveJvmSettings,
    filterApplicableJavaPaths,
    rankApplicableJvms,
    getLauncherRuntimeDir,
    latestOpenJDK,
    extractJdk
} = require('helios-core/java')

const AuthManager = require('../authmanager')
const ConfigManager = require('../configmanager')
const ContentManager = require('../contentmanager')
const DiscordWrapper = require('../discordwrapper')
const { DistroAPI } = require('../distromanager')
const { GAME_OPCODE } = require('../ipcconstants')
const Lang = require('../langloader')
const Modrinth = require('../modrinth')
const Vac = require('../vac')
const ProcessBuilder = require('../processbuilder')
const ProfileManager = require('../profilemanager')
const DistroSync = require('./distrosync')
const Baixador = require('./baixador')
const Conteudo = require('./conteudo')
const Instalador = require('./instalador')
const Meta = require('./metamodrinth')
const Instancias = require('../instancias')

const logger = LoggerUtil.getLogger('LaunchService')

const GAME_LAUNCH_REGEX = /^\[.+\]: (?:MinecraftForge .+ Initialized|ModLauncher .+ starting: .+|Loading Minecraft .+ with Fabric Loader .+)$/
const GAME_JOINED_REGEX = /\[.+\]: Sound engine started/
const MIN_LINGER = 5000

/**
 * FullRepair that forks repairreceiver.js, which keeps the player's in-game
 * settings instead of restoring the pack's copy on every launch.
 */
class ReceptorNoPrincipal extends EventEmitter {
    constructor(nome){
        super()
        this.id = crypto.randomUUID()
        const ouvir = (canal, fn) => {
            const handler = (event, id, ...args) => {
                if(id === this.id){
                    fn(...args)
                }
            }
            ipcRenderer.on(canal, handler)
            return () => ipcRenderer.removeListener(canal, handler)
        }
        const soltar = [
            ouvir('reparo:mensagem', mensagem => this.emit('message', mensagem)),
            ouvir('reparo:saida', texto => texto.trim().split('\n').forEach(line => logger.debug(`[repair] ${line}`))),
            ouvir('reparo:fim', codigo => {
                soltar.forEach(fn => fn())
                this.emit('close', codigo)
            })
        ]
        ipcRenderer.invoke('reparo:abrir', this.id, nome).catch(err => this.emit('error', err))
    }

    send(mensagem){
        ipcRenderer.send('reparo:enviar', this.id, mensagem)
    }

    kill(){
        ipcRenderer.send('reparo:matar', this.id)
    }

    disconnect(){
        this.kill()
    }
}

class SettingsSafeRepair extends FullRepair {
    spawnReceiver(){
        if(this.receiver != null){
            throw new Error('Receiver already spawned!')
        }
        this.receiver = new ReceptorNoPrincipal(this.receiverName())
    }
}

async function pedirTicket(account, modpack){
    const conta = { type: account.type, displayName: account.displayName, accessToken: account.accessToken }
    const r = await ipcRenderer.invoke('vac:ticket', conta, modpack)
    if(r.falha != null){
        throw Object.assign(new Error(r.erro), { falha: r.falha })
    }
    return r.ticket
}

class LaunchError extends Error {
    constructor(title, desc, cause){
        super(desc)
        this.title = title
        this.desc = desc
        this.cause = cause
    }
}

function motivo(err){
    const texto = err?.displayable || err?.message || (err != null ? String(err) : '')
    return texto || q('landing.dlAsync.seeConsoleForDetails')
}

function q(key, ph){
    try {
        return Lang.queryJS(key, ph)
    } catch {
        return key
    }
}

function noop(){}

function setProgressBar(value){
    try {
        require('@electron/remote').getCurrentWindow().setProgressBar(value)
    } catch {
        // Not in a window (tests).
    }
}

function appVersion(){
    try {
        return require('@electron/remote').app.getVersion()
    } catch {
        return require('../../../../package.json').version
    }
}

/** Busy flag: one prepare/launch at a time. */
let busy = false
/** Running game processes. */
const running = new Set()
/** True while the game owns the Discord status. */
let hasRPC = false

function isBusy(){
    return busy
}

function isRunning(){
    return running.size > 0
}

const stopRequested = new WeakSet()
let abort = null
let activeRepair = null

function abortPromise(signal){
    const p = new Promise((_, reject) => {
        if(signal == null){
            return
        }
        if(signal.aborted){
            reject(new Baixador.Cancelado())
            return
        }
        signal.addEventListener('abort', () => reject(new Baixador.Cancelado()), { once: true })
    })
    p.catch(() => {})
    return p
}

function stop(){
    abort?.abort()
    try {
        activeRepair?.childProcess?.kill()
    } catch {
        activeRepair = null
    }
    for(const proc of running){
        stopRequested.add(proc)
        proc.kill()
    }
}

async function updateLauncherPresence(resetTimer = false){
    if(!ConfigManager.getDiscordPresence()){
        DiscordWrapper.shutdownRPC()
        return
    }
    if(hasRPC){
        return
    }
    try {
        const distro = await DistroAPI.getDistribution()
        const serverId = ConfigManager.getSelectedServer()
        const serv = serverId == null || serverId === 'SELECT' ? null : distro.getServerById(serverId)
        DiscordWrapper.setPresence(distro.rawDistribution.discord, serv?.rawServer.discord, q('landing.discord.launcher'), { resetTimer })
    } catch(err){
        logger.warn('Unable to update Discord presence.', err)
    }
}

/**
 * Find or install a Java runtime for the selected profile.
 *
 * @param {object} h Handlers: onStatus, onProgress, askDownloadJava(options) => Promise<boolean>.
 * @returns {Promise<boolean>} False when the player declined to install Java.
 */
async function ensureJava(serv, configKey, h){
    const opts = serv.effectiveJavaOptions
    const current = ConfigManager.getJavaExecutable(configKey)
    if(ConfigManager.isManagedJava(current)){
        h.onStatus(q('landing.launch.pleaseWait'))
        const details = await validateSelectedJvm(ensureJavaDirIsRoot(current), opts.supported)
        if(details != null){
            return true
        }
    }
    h.onStatus(q('landing.systemScan.checking'))
    const roots = await new DirectoryBasedJavaDiscoverer([getLauncherRuntimeDir(ConfigManager.getDataDirectory())]).discover()
    const managed = filterApplicableJavaPaths(await resolveJvmSettings(roots), opts.supported)
    rankApplicableJvms(managed)
    const found = managed[0]
    if(found != null){
        ConfigManager.setJavaExecutable(configKey, javaExecFromRoot(found.path))
        ConfigManager.save()
        return true
    }
    const accept = await h.askDownloadJava({ major: opts.suggestedMajor })
    if(!accept){
        return false
    }
    await downloadJava(opts, configKey, h)
    return true
}

async function fetchJava(major, distribution, h){
    h.onStatus(q('landing.systemScan.javaDownloadPrepare'))
    const asset = await latestOpenJDK(major, ConfigManager.getDataDirectory(), distribution)
    if(asset == null){
        throw new LaunchError(q('landing.systemScan.javaDownloadFailureTitle'), q('landing.downloadJava.findJdkFailure'))
    }
    h.onStatus(`Baixando Java ${major}`)
    await Baixador.downloadAll([{ url: asset.url, path: asset.path, size: asset.size }], {
        signal: abort?.signal,
        concurrency: 1,
        onProgress: ({ phase, percent }) => {
            if(phase !== 'download' || percent == null){
                return
            }
            setProgressBar(percent / 100)
            h.onProgress({ phase: 'java', percent })
        }
    }).finally(() => setProgressBar(-1))
    if(!await validateLocalFile(asset.path, asset.algo, asset.hash)){
        throw new LaunchError(q('landing.systemScan.javaDownloadFailureTitle'), q('landing.downloadJava.javaDownloadCorruptedError'))
    }
    setProgressBar(2)
    h.onStatus(q('landing.downloadJava.extractingJava'))
    try {
        return await extractJdk(asset.path)
    } finally {
        setProgressBar(-1)
        h.onStatus(q('landing.downloadJava.javaInstalled'))
    }
}

async function downloadJava(opts, configKey, h){
    const exec = await fetchJava(opts.suggestedMajor, opts.distribution, h)
    ConfigManager.setJavaExecutable(configKey, exec)
    ConfigManager.save()
}

async function javaForInstance(inst, major, h){
    if(inst.javaPath){
        return inst.javaPath
    }
    h.onStatus(q('landing.systemScan.checking'))
    const roots = await new DirectoryBasedJavaDiscoverer([getLauncherRuntimeDir(ConfigManager.getDataDirectory())]).discover()
    const found = filterApplicableJavaPaths(await resolveJvmSettings(roots), `${major}.x`)
    rankApplicableJvms(found)
    if(found[0] != null){
        return javaExecFromRoot(found[0].path)
    }
    return fetchJava(major, undefined, h)
}

async function disableBlockedContent(serv, gameDir, h){
    let blocked
    try {
        blocked = await ContentManager.findBlocked(gameDir, Modrinth.getBlocklist(serv))
    } catch(err){
        logger.warn('Could not check content against the blocklist.', err)
        return
    }
    const disabled = []
    for(const item of blocked){
        try {
            await ContentManager.setEnabled(gameDir, item.type, item.fileName, false)
            disabled.push(item)
        } catch(err){
            logger.warn(`Could not disable blocked ${item.type} ${item.fileName}.`, err)
        }
    }
    if(disabled.length > 0){
        h.onBlocked(disabled)
    }
}

/**
 * Refresh the distribution, verify and download the selected server's files
 * for its selected profile, and disable blocked content.
 */
async function prepareFiles(h){
    h.onStatus(q('landing.dlAsync.loadingServerInfo'))
    let distro
    try {
        distro = await DistroAPI.refreshDistributionOrFallback()
        DistroSync.syncDistribution(distro)
        h.onDistro?.(distro)
    } catch(err){
        logger.error('Unable to refresh distribution index.', err)
        throw new LaunchError(q('landing.dlAsync.fatalError'), q('landing.dlAsync.unableToLoadDistributionIndex'))
    }
    const serv = distro.getServerById(ConfigManager.getSelectedServer())
    if(serv == null){
        throw new LaunchError(q('landing.dlAsync.fatalError'), q('landing.dlAsync.unableToLoadDistributionIndex'))
    }
    const profile = ProfileManager.getSelected(serv.rawServer.id)
    const gameDir = ProfileManager.getGameDir(serv.rawServer.id, profile.id)
    const configKey = ProfileManager.configKey(serv.rawServer.id, profile.id)

    const repair = new SettingsSafeRepair(
        ConfigManager.getCommonDirectory(),
        ProfileManager.getInstanceRoot(profile.id),
        ConfigManager.getLauncherDirectory(),
        serv.rawServer.id,
        DistroAPI.isDevMode()
    )
    repair.spawnReceiver()
    activeRepair = repair
    const receiverGone = new Promise((_, reject) => {
        repair.childProcess.once('error', reject)
        repair.childProcess.once('close', code => reject(new Error(`File check process exited with code ${code}.`)))
    })
    receiverGone.catch(() => {})
    const cancelled = abortPromise(abort?.signal)

    try {
        h.onStatus(q('landing.dlAsync.validatingFileIntegrity'))
        let invalid
        try {
            invalid = await Promise.race([repair.verifyFiles(percent => h.onProgress({ phase: 'verify', percent })), receiverGone, cancelled])
            h.onProgress({ phase: 'verify', percent: 100 })
        } catch(err){
            logger.error('Error during file validation.', err)
            throw new LaunchError(q('landing.dlAsync.errorDuringFileVerificationTitle'), motivo(err), err)
        }
        if(invalid > 0){
            h.onStatus(q('landing.dlAsync.downloadingFiles'))
            try {
                await Promise.race([repair.download(percent => {
                    setProgressBar(percent / 100)
                    h.onProgress({ phase: 'download', percent, files: invalid })
                }), receiverGone, cancelled])
                h.onProgress({ phase: 'download', percent: 100, files: invalid })
            } catch(err){
                logger.error('Error during file download.', err)
                throw new LaunchError(q('landing.dlAsync.errorDuringFileDownloadTitle'), motivo(err), err)
            } finally {
                setProgressBar(-1)
            }
        }
    } finally {
        activeRepair = null
        try {
            repair.destroyReceiver()
        } catch {
            // Already gone.
        }
    }
    Baixador.checkSignal(abort?.signal)
    try {
        const disabled = await ContentManager.disableModsOnVersionChange(gameDir, serv.rawServer.minecraftVersion)
        if(disabled.length > 0){
            h.onModsDisabled(disabled)
        }
    } catch(err){
        logger.warn('Could not check the profile mods against the Minecraft version.', err)
    }
    await disableBlockedContent(serv, gameDir, h)
    return { distro, serv, profile, gameDir, configKey }
}

function handlersWithDefaults(h){
    return {
        onStatus: noop,
        onProgress: noop,
        onBlocked: noop,
        onModsDisabled: noop,
        onLog: noop,
        onStarted: noop,
        onExit: noop,
        askDownloadJava: async () => false,
        ...h
    }
}

/**
 * Verify and download the selected server's files without starting the game
 * (used by "update modpack" actions).
 */
async function verifyOnly(handlers){
    if(busy || isRunning()){
        return false
    }
    const h = handlersWithDefaults(handlers)
    busy = true
    try {
        await prepareFiles(h)
        return true
    } finally {
        busy = false
    }
}

async function newestCrashReport(gameDir, since){
    try {
        const dir = path.join(gameDir, 'crash-reports')
        const files = await fs.readdir(dir)
        let best = null
        for(const f of files){
            const st = await fs.stat(path.join(dir, f))
            if(st.mtimeMs >= since && (best == null || st.mtimeMs > best.mtime)){
                best = { path: path.join(dir, f), mtime: st.mtimeMs }
            }
        }
        return best?.path ?? null
    } catch {
        return null
    }
}

const INSTANCE_LAUNCH_REGEX = /(?:MinecraftForge .+ Initialized|ModLauncher .+ starting: .+|Loading Minecraft .+ with Fabric Loader .+|Setting user: .+|Backend library: .+|LWJGL Version: .+|Forge Mod Loader version .+ loading)/

function log4jXmlReader(){
    let meta = null
    let buffer = null
    const time = ts => new Date(Number(ts)).toLocaleTimeString('pt-BR', { hour12: false })
    return line => {
        if(buffer != null){
            const end = line.indexOf(']]>')
            if(end === -1){
                buffer.push(line)
                return []
            }
            buffer.push(line.slice(0, end))
            const out = buffer
            buffer = null
            return out.map((l, i) => (i === 0 && meta ? `[${time(meta.ts)}] [${meta.thread}/${meta.level}]: ${l}` : l))
        }
        const ev = /<log4j:Event [^>]*timestamp="(\d+)" level="(\w+)" thread="([^"]*)"/.exec(line)
        if(ev){
            meta = { ts: ev[1], level: ev[2], thread: ev[3] }
            return []
        }
        const cdata = /<log4j:(?:Message|Throwable)><!\[CDATA\[(.*)$/.exec(line)
        if(cdata){
            const rest = cdata[1]
            const end = rest.indexOf(']]>')
            if(end !== -1){
                const msg = rest.slice(0, end)
                return [meta ? `[${time(meta.ts)}] [${meta.thread}/${meta.level}]: ${msg}` : msg]
            }
            buffer = [rest]
            return []
        }
        if(/^\s*<\/?log4j:/.test(line)){
            return []
        }
        return [line]
    }
}

function watchGame(proc, { h, account, gameDir, startedAt, exitInfo, startRpc, onFinish, launchRegex = GAME_LAUNCH_REGEX, xmlLogs = false }){
    running.add(proc)

    let started = false
    const joinedRegex = new RegExp(`\\[.+\\]: \\[CHAT\\] ${account.displayName} joined the game`)
    const readers = { stdout: xmlLogs ? log4jXmlReader() : l => [l], stderr: xmlLogs ? log4jXmlReader() : l => [l] }
    const emitLines = (stream) => (data) => {
        for(const line of `${data}`.split(/\r?\n/).flatMap(readers[stream])){
            if(line.trim() === ''){
                continue
            }
            h.onLog({ stream, line })
            if(!started && stream === 'stdout' && launchRegex.test(line.trim())){
                started = true
                const onPlay = ConfigManager.getLauncherOnPlay()
                if(onPlay === 'tray'){
                    ipcRenderer.send(GAME_OPCODE.HIDE_LAUNCHER)
                } else if(onPlay === 'minimize'){
                    ipcRenderer.send(GAME_OPCODE.MINIMIZE_LAUNCHER)
                }
                const wait = Math.max(0, MIN_LINGER - (Date.now() - startedAt))
                setTimeout(() => {
                    if(hasRPC && proc.exitCode == null){
                        DiscordWrapper.updateDetails(q('landing.discord.loading'))
                    }
                    h.onStarted()
                }, wait)
            } else if(hasRPC && started){
                if(joinedRegex.test(line)){
                    DiscordWrapper.updateDetails(q('landing.discord.joined'))
                } else if(GAME_JOINED_REGEX.test(line)){
                    DiscordWrapper.updateDetails(q('landing.discord.joining'))
                }
            }
        }
    }
    proc.stdout.setEncoding('utf8')
    proc.stderr.setEncoding('utf8')
    proc.stdout.on('data', emitLines('stdout'))
    proc.stderr.on('data', emitLines('stderr'))

    startRpc?.()

    let closed = false
    const finish = async (code) => {
        if(closed){
            return
        }
        closed = true
        running.delete(proc)
        ipcRenderer.send(GAME_OPCODE.SHOW_LAUNCHER)
        if(hasRPC){
            hasRPC = false
            updateLauncherPresence(true)
        }
        const crashReport = code !== 0 ? await newestCrashReport(gameDir, startedAt) : null
        await onFinish?.({ code, started })
        h.onExit({ code, started, crashReport, stoppedByPlayer: stopRequested.has(proc), gameDir, startedAt, accessToken: account.accessToken, ...exitInfo })
    }
    proc.on('close', code => { finish(code) })
    proc.on('error', err => {
        logger.error('Game process error', err)
        if(proc.pid == null){
            finish(-1)
        }
    })
}

/**
 * Launch the selected profile of the selected server with the selected account.
 * Throws a LaunchError (title, desc) for anything the player should see.
 *
 * @param {object} handlers onStatus(text), onProgress({phase, percent}),
 * askDownloadJava({major}), onBlocked(items), onModsDisabled(fileNames), onLog({stream, line}),
 * onStarted(), onExit({code, started, crashReport}).
 * @returns {Promise<boolean>} False when nothing was started (busy, or Java declined).
 */
async function launch(handlers){
    if(busy || isRunning()){
        return false
    }
    const h = handlersWithDefaults(handlers)
    const account = ConfigManager.getSelectedAccount()
    if(account == null){
        throw new LaunchError(q('landing.launch.failureTitle'), 'Entre em uma conta antes de jogar.')
    }
    busy = true
    abort = new AbortController()
    const signal = abort.signal
    try {
        const distro0 = await DistroAPI.getDistribution()
        const serv0 = distro0.getServerById(ConfigManager.getSelectedServer())
        if(serv0 == null){
            throw new LaunchError(q('landing.dlAsync.fatalError'), q('landing.dlAsync.unableToLoadDistributionIndex'))
        }
        if(!await ensureJava(serv0, ProfileManager.getSelectedConfigKey(serv0.rawServer.id), h)){
            return false
        }

        Baixador.checkSignal(signal)
        const { distro, serv, gameDir, configKey } = await prepareFiles(h)
        Baixador.checkSignal(signal)
        await Conteudo.sincronizarRede(gameDir, h, signal)
        await Conteudo.sincronizar(gameDir, h, signal)

        h.onStatus(q('landing.dlAsync.preparingToLaunch'))
        // O token do Minecraft vence em 24h; sem renovar aqui o jogo abre com ele vencido e o servidor recusa ("Invalid session").
        if(!await AuthManager.validateSelected()){
            throw new LaunchError(q('landing.launch.failureTitle'), 'A sessão da conta expirou. Entre de novo com a Microsoft para jogar.')
        }
        const modLoaderData = await new DistributionIndexProcessor(ConfigManager.getCommonDirectory(), distro, serv.rawServer.id).loadModLoaderVersionJson(serv)
        const versionData = await new MojangIndexProcessor(ConfigManager.getCommonDirectory(), serv.rawServer.minecraftVersion).getVersionJson()

        const ticketFile = path.join(ConfigManager.getLauncherDirectory(), 'vac-ticket.json')
        let ticket = null
        try {
            ticket = await pedirTicket(account, { id: serv.rawServer.id, version: distro.rawDistribution.version })
            Vac.saveTicket(ticketFile, ticket)
        } catch(err) {
            logger.warn('Ticket de entrada não emitido.', err)
            const failure = err.falha ?? Vac.ticketFailure(err)
            if(failure.code === 'LAUNCHER_DESATUALIZADO'){
                ipcRenderer.send('autoUpdateAction', 'checkForUpdate')
            }
            // Site fora do ar não impede de jogar: vai o último ticket que ainda vale, ou o jogo abre sem ticket.
            if(failure.code === 'REDE' || failure.code.startsWith('HTTP_5')){
                ticket = Vac.cachedTicket(ticketFile, account.displayName)
                logger.warn(ticket ? 'Site fora do ar, usando o último ticket.' : 'Site fora do ar e sem ticket válido, abrindo o jogo sem ticket.')
            } else if(process.defaultApp !== true){
                throw new LaunchError(failure.code === 'LAUNCHER_DESATUALIZADO' ? 'Launcher desatualizado' : 'Não foi possível entrar', failure.message)
            }
        }

        Baixador.checkSignal(signal)
        h.onStatus(q('landing.dlAsync.launchingGame'))
        const pb = new ProcessBuilder(serv, versionData, modLoaderData, account, appVersion(), { gameDir, configKey })
        const startedAt = Date.now()
        const proc = pb.build()
        proc.stdin.end(ticket ? `${ticket.ticket}\n${ticket.key}\n` : '')
        watchGame(proc, {
            h,
            account,
            gameDir,
            startedAt,
            exitInfo: { configKey, serverId: serv.rawServer.id },
            startRpc: () => {
                if(ConfigManager.getDiscordPresence() && distro.rawDistribution.discord != null && serv.rawServer.discord != null){
                    DiscordWrapper.initRPC(distro.rawDistribution.discord, serv.rawServer.discord)
                    hasRPC = true
                }
            }
        })
        return true
    } catch(err){
        if(signal.aborted || err?.cancelled){
            logger.info('Abertura cancelada pelo jogador.')
            return false
        }
        if(err instanceof LaunchError){
            throw err
        }
        logger.error('Unhandled error during launch.', err)
        throw new LaunchError(q('landing.launch.failureTitle'), motivo(err), err)
    } finally {
        busy = false
        abort = null
    }
}

async function launchInstance(id, handlers){
    if(busy || isRunning()){
        return false
    }
    const h = handlersWithDefaults(handlers)
    const account = ConfigManager.getSelectedAccount()
    if(account == null){
        throw new LaunchError(q('landing.launch.failureTitle'), 'Entre em uma conta antes de jogar.')
    }
    busy = true
    abort = new AbortController()
    const signal = abort.signal
    try {
        const dataDir = ConfigManager.getDataDirectory()
        const commonDir = ConfigManager.getCommonDirectory()
        const inst = await Instancias.get(dataDir, id)
        if(inst == null){
            throw new LaunchError('Modpack não encontrado', 'Este modpack foi apagado.')
        }
        const gameDir = Instancias.gameDir(dataDir, id)
        await fs.ensureDir(gameDir)
        h.onStatus('Carregando a versão do Minecraft')
        let version
        try {
            version = await Meta.resolve(commonDir, inst)
        } catch(err){
            logger.error('Versão da instância não carregou.', err)
            throw new LaunchError('Versão indisponível', 'Não foi possível baixar as informações desta versão. Verifique a conexão e tente de novo.')
        }
        Baixador.checkSignal(signal)
        const javaExec = await javaForInstance(inst, Instalador.javaMajor(version), h)
        Baixador.checkSignal(signal)
        let index
        try {
            index = (await Instalador.install({ commonDir, gameDir, version, javaExec, signal, onStatus: h.onStatus, onProgress: h.onProgress })).index
        } catch(err){
            if(err?.cancelled){
                throw err
            }
            logger.error('Instalação da instância falhou.', err)
            throw new LaunchError('Não foi possível instalar', motivo(err), err)
        }
        Baixador.checkSignal(signal)
        h.onStatus(q('landing.dlAsync.preparingToLaunch'))
        if(!await AuthManager.validateSelected()){
            throw new LaunchError(q('landing.launch.failureTitle'), 'A sessão da conta expirou. Entre de novo com a Microsoft para jogar.')
        }
        const nativesDir = path.join(os.tmpdir(), ConfigManager.getTempNativeFolder(), crypto.randomBytes(16).toString('hex'))
        const ramMb = inst.ramMb ?? Math.round((ConfigManager.getGlobalMaxRAM() ?? 4) * 1024)
        const args = Instalador.buildArgs({
            commonDir,
            gameDir,
            version,
            index,
            nativesDir,
            account,
            ramMb,
            jvmArgs: inst.jvmArgs,
            width: inst.width ?? ConfigManager.getGameWidth(),
            height: inst.height ?? ConfigManager.getGameHeight(),
            fullscreen: inst.fullscreen,
            launcherVersion: appVersion(),
            clientToken: ConfigManager.getClientToken()
        })
        Baixador.checkSignal(signal)
        h.onStatus(q('landing.dlAsync.launchingGame'))
        const startedAt = Date.now()
        const proc = child_process.spawn(javaExec, args, { cwd: gameDir, detached: true })
        proc.unref()
        proc.on('close', () => {
            fs.remove(nativesDir).catch(() => {})
        })
        Instancias.update(dataDir, id, { lastPlayed: new Date().toISOString() }).catch(() => {})
        watchGame(proc, {
            h,
            account,
            gameDir,
            startedAt,
            exitInfo: { configKey: null, serverId: id, instance: true },
            launchRegex: INSTANCE_LAUNCH_REGEX,
            xmlLogs: true,
            onFinish: async ({ started }) => {
                if(!started){
                    return
                }
                const cur = await Instancias.get(dataDir, id)
                if(cur != null){
                    await Instancias.update(dataDir, id, { playTimeMs: cur.playTimeMs + (Date.now() - startedAt) }).catch(() => {})
                }
            }
        })
        return true
    } catch(err){
        if(signal.aborted || err?.cancelled){
            logger.info('Abertura cancelada pelo jogador.')
            return false
        }
        if(err instanceof LaunchError){
            throw err
        }
        logger.error('Erro ao abrir a instância.', err)
        throw new LaunchError(q('landing.launch.failureTitle'), motivo(err), err)
    } finally {
        busy = false
        abort = null
    }
}

module.exports = {
    LaunchError,
    isBusy,
    isRunning,
    stop,
    launch,
    launchInstance,
    verifyOnly,
    updateLauncherPresence,
    GAME_LAUNCH_REGEX
}
