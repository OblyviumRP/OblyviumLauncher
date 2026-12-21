const fs = require('fs-extra')
const os = require('os')
const path = require('path')
const net = require('net')
const dns = require('dns').promises
const got = require('got')
const { execFile } = require('child_process')
const { version } = require('../../../package.json')

const CRASH_URL = process.env.OBLYVIUM_CRASH_URL || 'https://api.oblyvium.com.br/api/launcher/crash'
const MAX_FILE_CHARS = 500000
const LOG_LINES = 1500
const HIDDEN = '[oculto]'

function escapeRegex(s){
    return s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
}

function redactor(secrets, home = os.homedir(), user = os.userInfo().username){
    const rules = []
    for(const s of secrets){
        if(typeof s === 'string' && s.length >= 8){
            rules.push([new RegExp(escapeRegex(s), 'g'), HIDDEN])
        }
    }
    rules.push([/(--accessToken[\s=]+)\S+/g, `$1${HIDDEN}`])
    rules.push([/^((?:USERNAME|USERPROFILE|HOMEPATH|USERDOMAIN\w*|COMPUTERNAME|LOGONSERVER|ONEDRIVE\w*)\s*=).*$/gmi, `$1${HIDDEN}`])
    if(home){
        for(const h of new Set([home, home.replace(/\\/g, '/')])){
            rules.push([new RegExp(escapeRegex(h), 'gi'), '%USERPROFILE%'])
        }
    }
    if(user){
        rules.push([new RegExp(`([\\\\/]Users[\\\\/]+)${escapeRegex(user)}(?=[\\\\/"'\\s]|$)`, 'gim'), `$1${HIDDEN}`])
    }
    return (text) => rules.reduce((acc, [re, to]) => acc.replace(re, to), text)
}

function head(text, max = MAX_FILE_CHARS){
    return text.length > max ? `${text.slice(0, max)}\n[... cortado ...]` : text
}

function foldRepeats(all){
    const body = line => line.replace(/^\[\d\d:\d\d:\d\d\] /, '')
    const out = []
    let run = 0
    for(let i = 0; i < all.length; i++){
        if(i > 0 && all[i] !== '' && body(all[i]) === body(all[i - 1])){
            run++
            continue
        }
        if(run > 0) out.push(`[... linha repetida mais ${run} vezes ...]`)
        run = 0
        out.push(all[i])
    }
    if(run > 0) out.push(`[... linha repetida mais ${run} vezes ...]`)
    return out
}

function tailLines(text, lines = LOG_LINES, max = MAX_FILE_CHARS){
    const all = foldRepeats(text.split(/\r?\n/))
    const cut = all.length > lines
    let out = cut ? all.slice(-lines).join('\n') : all.join('\n')
    if(out.length <= max) return cut ? `[... início cortado ...]\n${out}` : out
    return `[... início cortado ...]\n${out.slice(-max)}`
}

async function readIfNewer(file, since){
    try {
        const st = await fs.stat(file)
        if(since != null && st.mtimeMs < since - 2000) return null
        return await fs.readFile(file, 'utf8')
    } catch {
        return null
    }
}

async function newestMatching(dir, pattern, since){
    try {
        let best = null
        for(const f of await fs.readdir(dir)){
            if(!pattern.test(f)) continue
            const st = await fs.stat(path.join(dir, f))
            if(st.mtimeMs >= since - 2000 && (best == null || st.mtimeMs > best.mtime)){
                best = { file: path.join(dir, f), mtime: st.mtimeMs }
            }
        }
        return best?.file ?? null
    } catch {
        return null
    }
}

function newestHsErr(gameDir, since){
    return newestMatching(gameDir, /^hs_err_pid\d+\.log$/, since)
}

function modsFromLog(log){
    const at = /Loading \d+ mods:\r?\n/.exec(log)
    if(at == null) return []
    const mods = []
    for(const line of log.slice(at.index + at[0].length).split(/\r?\n/)){
        const m = /^\t- (.+)$/.exec(line)
        if(m) mods.push(m[1].trim().slice(0, 200))
        else if(!/^\t\s/.test(line)) break
    }
    return mods.slice(0, 500)
}

function javaFrom(texts){
    for(const t of texts){
        const m = /^\s*Java Version: (.+)$/m.exec(t) ?? /^# JRE version: (.+)$/m.exec(t)
        if(m) return m[1].trim().slice(0, 160)
    }
    return 'desconhecido'
}

function ramMb(value){
    const m = /^(\d+)([GM])$/i.exec(String(value ?? '').trim())
    if(m == null) return 0
    return m[2].toUpperCase() === 'G' ? Number(m[1]) * 1024 : Number(m[1])
}

const GPU_VENDORS = { 0x10de: 'NVIDIA', 0x1002: 'AMD', 0x1022: 'AMD', 0x8086: 'Intel', 0x106b: 'Apple', 0x5143: 'Qualcomm', 0x13b5: 'ARM', 0x1414: 'Microsoft' }

function hex(n){
    return `0x${Number(n).toString(16).padStart(4, '0')}`
}

function gpusFrom(devices){
    if(!Array.isArray(devices)) return []
    return devices
        .filter(d => d != null && d.vendorId !== 0x1414)
        .slice(0, 8)
        .map(d => ({
            name: String(d.deviceString || `${hex(d.vendorId)}:${hex(d.deviceId)}`).slice(0, 200),
            vendor: String(GPU_VENDORS[d.vendorId] ?? d.driverVendor ?? hex(d.vendorId)).slice(0, 120),
            driver: String(d.driverVersion ?? '').slice(0, 120)
        }))
}

async function minecraftHsErr(dir, since){
    const file = await newestHsErr(dir, since)
    if(file == null) return null
    const text = await readIfNewer(file, since)
    return text != null && /KnotClient|net\.minecraft/.test(text) ? file : null
}

const JAVA_EXE = /\bjavaw?\.exe\b/i

function rodarPowerShell(script){
    return new Promise(resolve => {
        execFile('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script],
            { timeout: 20000, windowsHide: true, maxBuffer: 4 * 1024 * 1024 },
            (err, stdout) => resolve(err ? null : stdout))
    })
}

function textoEventos(json){
    let lista
    try {
        lista = JSON.parse(json)
    } catch {
        return null
    }
    if(!Array.isArray(lista)) lista = lista == null ? [] : [lista]
    const linhas = lista
        .filter(e => e != null && typeof e.texto === 'string' && JAVA_EXE.test(e.texto))
        .slice(0, 8)
        .map(e => `[${e.hora}] ${e.fonte} (${e.id})\n${e.texto.trim()}\n`)
    return linhas.length > 0 ? linhas.join('\n') : null
}

async function eventosWindows(desde, { plataforma = process.platform, rodar = rodarPowerShell, agora = Date.now() } = {}){
    if(plataforma !== 'win32') return null
    const minutos = Math.min(24 * 60, Math.ceil((agora - (desde ?? agora - 3600000)) / 60000) + 2)
    const script = [
        '[Console]::OutputEncoding = [Text.Encoding]::UTF8',
        `$ev = Get-WinEvent -FilterHashtable @{LogName='Application'; Id=1000,1001,1002; StartTime=(Get-Date).AddMinutes(-${minutos})} -ErrorAction SilentlyContinue`,
        "@($ev | Select-Object @{n='hora';e={$_.TimeCreated.ToString('o')}}, @{n='id';e={$_.Id}}, @{n='fonte';e={$_.ProviderName}}, @{n='texto';e={$_.Message}}) | ConvertTo-Json -Compress"
    ].join('; ')
    const saida = await rodar(script)
    return saida == null || saida.trim() === '' ? null : textoEventos(saida.trim())
}

const DROP_LINE = /^\[(\d\d:\d\d:\d\d)\] \[[^\]]*\/WARN\]: Client disconnected with reason: (.*)$/
// Reinício e desligamento do servidor, whitelist e banimento: o servidor já sabe, não é queda do jogador.
const NOT_A_DROP = /Server closed|Server is restarting|Proxy shutting down|not whitelisted|banned|banid|Entre pelo Oblyvium Launcher/i

// A rede caiu: os textos de desconexão do Minecraft 26.3 em en, pt_br e es_es (o log sai no idioma do jogo) ou uma
// exceção do Java. O resto é o servidor expulsando, com motivo próprio. Igual ao `is_network` do launcher 6.0.
const NETWORK = new RegExp('^(Timed out|Tempo esgotado|Tiempo de espera agotado|End of stream|Fim da transmissão|Fin de la conexión'
    + '|Connection Lost|Conexão perdida|Conexión perdida|Network Protocol Error|Erro no protocolo de rede|Error de protocolo de red'
    + '|Failed to connect to the server|Falha ao se conectar ao servidor|Error al conectar con el servidor'
    + '|Connection failed while transferring|A conexão falhou ao transferir|Error de conexión al transferir'
    + '|Unknown host|Host desconhecido|Anfitrión desconocido|Disconnected|Desconectado)\\b'
    + '|Exception|Connection reset|Connection refused|forcibly closed', 'i')

// Sair pelo menu não grava essa linha; ela só aparece quando a conexão cai ou o jogador é expulso.
function disconnects(log){
    if(log == null) return []
    const out = []
    for(const line of log.split(/\r?\n/)){
        const m = DROP_LINE.exec(line)
        if(m && !NOT_A_DROP.test(m[2])) out.push({ time: m[1], reason: m[2].trim().slice(0, 300) })
    }
    return out
}

function dropsFromLog(log){
    return disconnects(log).filter(d => NETWORK.test(d.reason)).map(d => `[${d.time}] ${d.reason}`).slice(-50)
}

// A última expulsão da partida: o jogador vê um aviso com o motivo, sem relatório.
function kickFromLog(log){
    const kick = disconnects(log).filter(d => !NETWORK.test(d.reason)).pop()
    return kick ? `[${kick.time}] ${kick.reason}` : null
}

// A primeira linha segue o "Description:" do crash report, que o site usa como título do relatório.
function dropFile(drops){
    return `Description: Queda do servidor\n${drops.join('\n')}\n`
}

async function sessionDrops(gameDir, startedAt){
    const log = await readIfNewer(path.join(gameDir, 'logs', 'latest.log'), startedAt)
    return { drops: dropsFromLog(log), kick: kickFromLog(log) }
}

const TCP_ATTEMPTS = 4
const TCP_TIMEOUT_MS = 1500
const SITE_URL = 'https://api.oblyvium.com.br'

function tcpConnect(host, port, timeoutMs = TCP_TIMEOUT_MS){
    return new Promise((resolve) => {
        const started = Date.now()
        const socket = net.connect({ host, port })
        const done = (result) => { socket.destroy(); resolve(result) }
        socket.setTimeout(timeoutMs, () => done({ ok: false, error: 'tempo esgotado' }))
        socket.once('connect', () => done({ ok: true, ms: Date.now() - started }))
        socket.once('error', (err) => done({ ok: false, error: err.code || err.message }))
    })
}

/**
 * Teste de rede até o servidor na hora do relatório: separa "a internet do jogador caiu" de "o servidor caiu".
 * `status` é o ping de status do Minecraft (injetado: o helios-core vive no renderer).
 */
// O DNS do sistema pode ser um resolvedor local que o c-ares do Node não alcança (aparece como 127.0.0.1);
// aí a consulta, que só leva o nosso domínio, vai para resolvedores públicos.
async function resolveMinecraftSrv(host){
    const name = `_minecraft._tcp.${host}`
    try {
        return await dns.resolveSrv(name)
    } catch {
        const resolver = new dns.Resolver({ timeout: 2000, tries: 1 })
        resolver.setServers(['1.1.1.1', '8.8.8.8'])
        return resolver.resolveSrv(name)
    }
}

async function networkCheck({ host, port, status, connect = tcpConnect, lookup = (h) => dns.lookup(h, { all: true }), srv = resolveMinecraftSrv, site = () => got.head(SITE_URL, { timeout: { request: 4000 }, throwHttpErrors: false, retry: { limit: 0 } }) }){
    const at = new Date()
    const address = `${host}:${port}`
    // Sem porta no endereço o Minecraft segue o SRV (jogar.oblyvium.com.br aponta para outra porta).
    if(port === 25565){
        const records = await srv(host).catch(() => [])
        if(records.length){
            const best = [...records].sort((a, b) => a.priority - b.priority)[0]
            host = best.name
            port = best.port
        }
    }
    const measure = async (fn) => {
        const started = Date.now()
        try {
            const value = await fn()
            return { ok: true, ms: Date.now() - started, value }
        } catch (err) {
            return { ok: false, ms: Date.now() - started, error: String(err?.code || err?.message || err).slice(0, 120) }
        }
    }
    const dnsResult = await measure(() => lookup(host))
    const tcpRun = (async () => {
        const out = []
        for(let i = 0; i < TCP_ATTEMPTS; i++) out.push(await connect(host, port))
        return out
    })()
    const statusWithLimit = () => Promise.race([status(host, port), new Promise((_, reject) => setTimeout(() => reject(new Error('tempo esgotado')), 5000).unref?.())])
    const [tcp, ping, web] = await Promise.all([tcpRun, measure(statusWithLimit), measure(site)])
    return networkFile({ at, address, host, port, dns: dnsResult, tcp, ping, web })
}

function networkFile({ at, address, host, port, dns: d, tcp, ping, web }){
    const target = `${host}:${port}`
    const lines = [`Teste de rede em ${at.toISOString()} até ${address}` + (address === target ? '' : ` (SRV: ${target})`)]
    lines.push(d.ok ? `DNS: ${d.value.map((a) => a.address).join(', ')} (${d.ms} ms)` : `DNS: falhou (${d.error})`)
    const okTcp = tcp.filter((t) => t.ok)
    lines.push(`TCP no proxy: ${okTcp.length}/${tcp.length} conectaram` + (okTcp.length ? `, ${okTcp.map((t) => t.ms).join(' / ')} ms` : ''))
    for(const t of tcp) if(!t.ok) lines.push(`  falha: ${t.error}`)
    lines.push(ping.ok
        ? `Ping de status do Minecraft: ${ping.ms} ms, ${ping.value?.players?.online ?? '?'} online, versão ${ping.value?.version?.name ?? '?'}`
        : `Ping de status do Minecraft: falhou (${ping.error})`)
    lines.push(web.ok ? `Site (api.oblyvium.com.br): respondeu em ${web.ms} ms` : `Site (api.oblyvium.com.br): falhou (${web.error})`)
    return lines.join('\n') + '\n'
}

async function collect({ gameDir, crashReport, startedAt, maxRam, secrets = [], gpuDevices = [], tmpDir = os.tmpdir(), eventos = eventosWindows }){
    const redact = redactor(secrets)
    const files = []
    const raw = []
    if(crashReport){
        const text = await readIfNewer(crashReport, null)
        if(text != null){
            raw.push(text)
            files.push({ name: path.basename(crashReport), content: head(redact(text)) })
        }
    }
    const hsErr = await newestHsErr(gameDir, startedAt) ?? await minecraftHsErr(tmpDir, startedAt)
    if(hsErr){
        const text = await readIfNewer(hsErr, startedAt)
        if(text != null){
            raw.push(text)
            files.push({ name: path.basename(hsErr), content: head(redact(text)) })
        }
    }
    const hang = await newestMatching(path.join(gameDir, 'travamentos'), /^travamento-[\d-]+\.txt$/, startedAt)
    if(hang){
        const text = await readIfNewer(hang, startedAt)
        if(text != null){
            files.push({ name: path.basename(hang), content: head(redact(text)) })
        }
    }
    const log = await readIfNewer(path.join(gameDir, 'logs', 'latest.log'), startedAt)
    if(log != null){
        files.push({ name: 'latest.log', content: tailLines(redact(log)) })
    }
    const windows = await eventos(startedAt)
    if(windows != null){
        files.push({ name: 'eventos-windows.txt', content: head(redact(windows)) })
    }
    return {
        files,
        system: {
            os: `${os.version()} ${os.release()} (${os.arch()})`.slice(0, 160),
            java: javaFrom(raw),
            totalRamMb: Math.round(os.totalmem() / 1048576),
            maxRamMb: ramMb(maxRam),
            mods: log != null ? modsFromLog(log) : [],
            gpus: gpusFrom(gpuDevices)
        }
    }
}

async function send(report){
    try {
        await got.post(CRASH_URL, {
            headers: { 'user-agent': `OblyviumRP/OblyviumLauncher/${version}` },
            json: { ...report, launcherVersion: version },
            timeout: 30000,
            retry: 0,
            responseType: 'json'
        })
    } catch(err){
        const message = err?.response?.body?.error?.message
        throw new Error(typeof message === 'string' ? message : 'Não foi possível enviar o relatório. Confira a internet e tente de novo.')
    }
}

const PENDING_MAX_AGE_MS = 24 * 60 * 60 * 1000
const SEEN_FILE = 'crash-visto'

async function subdirs(dir){
    try {
        return (await fs.readdir(dir, { withFileTypes: true })).filter(d => d.isDirectory()).map(d => path.join(dir, d.name))
    } catch {
        return []
    }
}

async function gameDirs(instanceDir){
    const profiles = path.join(instanceDir, '.perfis')
    const dirs = (await subdirs(instanceDir)).filter(d => d !== profiles)
    for(const p of await subdirs(profiles)){
        dirs.push(...await subdirs(p))
    }
    return dirs
}

async function pendingHsErr(instanceDir, seenMs, now = Date.now()){
    const since = Math.max(seenMs ?? 0, now - PENDING_MAX_AGE_MS)
    let best = null
    for(const gameDir of await gameDirs(instanceDir)){
        const file = await newestHsErr(gameDir, since + 2000)
        if(file == null) continue
        const mtime = (await fs.stat(file)).mtimeMs
        if(mtime > since && (best == null || mtime > best.mtime)){
            best = { gameDir, serverId: path.basename(gameDir), file, mtime }
        }
    }
    return best
}

async function readSeen(launcherDir){
    try {
        const n = Number((await fs.readFile(path.join(launcherDir, SEEN_FILE), 'utf8')).trim())
        return Number.isFinite(n) ? n : null
    } catch {
        return null
    }
}

async function writeSeen(launcherDir, ms = Date.now()){
    try {
        await fs.outputFile(path.join(launcherDir, SEEN_FILE), String(ms))
    } catch {
        return
    }
}

const UPDATE_PENDING_FILE = 'atualizacao-pendente.json'
const UPDATE_LOG_FILE = 'atualizacao.log'
const UPDATE_REOPEN_MS = 5 * 60 * 1000

async function pendingUpdateFailure(launcherDir, current = version, now = Date.now()){
    let marker
    try {
        marker = JSON.parse(await fs.readFile(path.join(launcherDir, UPDATE_PENDING_FILE), 'utf8'))
    } catch {
        return null
    }
    if(marker == null || typeof marker.em !== 'number') return null
    if(current === marker.para && now - marker.em < UPDATE_REOPEN_MS){
        await clearUpdateFailure(launcherDir)
        return null
    }
    return { de: String(marker.de ?? '?'), para: String(marker.para ?? '?'), em: marker.em, atual: current }
}

async function clearUpdateFailure(launcherDir){
    await fs.remove(path.join(launcherDir, UPDATE_PENDING_FILE)).catch(() => undefined)
}

async function updateFailureReport(launcherDir, failure, { secrets = [], gpuDevices = [] } = {}){
    const redact = redactor(secrets)
    const motivo = failure.atual === failure.para
        ? `A versão ${failure.para} foi instalada, mas o launcher só abriu de novo ${Math.round((Date.now() - failure.em) / 60000)} min depois do clique.`
        : `O launcher continua na ${failure.atual}; a ${failure.para} não foi instalada.`
    const files = [{ name: 'atualizacao.txt', content: `Description: Falha na atualização do launcher\nDe ${failure.de} para ${failure.para}, clique em ${new Date(failure.em).toISOString()}. ${motivo}\n` }]
    for(const name of [UPDATE_LOG_FILE + '.1', UPDATE_LOG_FILE]){
        const text = await readIfNewer(path.join(launcherDir, name), null)
        if(text != null) files.push({ name, content: tailLines(redact(text)) })
    }
    return {
        files,
        system: {
            os: `${os.version()} ${os.release()} (${os.arch()})`.slice(0, 160),
            java: 'desconhecido',
            totalRamMb: Math.round(os.totalmem() / 1048576),
            maxRamMb: 0,
            mods: [],
            gpus: gpusFrom(gpuDevices)
        }
    }
}

const LAUNCHER_LOG_FILE = 'launcher.log'
const LAUNCHER_LOG_MAX = 1024 * 1024

function detalheDoErro(err){
    const partes = []
    for(let e = err, i = 0; e != null && i < 5; e = e.cause, i++){
        partes.push(e?.stack || e?.message || String(e))
    }
    return partes.join('\nCausa: ')
}

async function registrarFalha(launcherDir, falha){
    const arquivo = path.join(launcherDir, LAUNCHER_LOG_FILE)
    try {
        const st = await fs.stat(arquivo).catch(() => null)
        if(st != null && st.size > LAUNCHER_LOG_MAX){
            await fs.move(arquivo, arquivo + '.1', { overwrite: true })
        }
        await fs.appendFile(arquivo, `[${new Date(falha.em).toISOString()}] ${falha.contexto} (${falha.serverId}): ${falha.titulo}: ${falha.mensagem}\n${falha.detalhe}\n\n`)
    } catch {
        return
    }
}

async function launchFailureReport(launcherDir, falha, { secrets = [], gpuDevices = [] } = {}){
    const redact = redactor(secrets)
    const files = [{ name: 'falha.txt', content: redact(`Description: ${falha.contexto}\n${falha.titulo}: ${falha.mensagem}\nEm ${new Date(falha.em).toISOString()}\n\n${falha.detalhe}\n`) }]
    const log = await readIfNewer(path.join(launcherDir, LAUNCHER_LOG_FILE), null)
    if(log != null) files.push({ name: LAUNCHER_LOG_FILE, content: tailLines(redact(log)) })
    return {
        files,
        system: {
            os: `${os.version()} ${os.release()} (${os.arch()})`.slice(0, 160),
            java: 'desconhecido',
            totalRamMb: Math.round(os.totalmem() / 1048576),
            maxRamMb: 0,
            mods: [],
            gpus: gpusFrom(gpuDevices)
        }
    }
}

module.exports = { detalheDoErro, registrarFalha, launchFailureReport, pendingUpdateFailure, clearUpdateFailure, updateFailureReport, collect, send, dropsFromLog, kickFromLog, dropFile, sessionDrops, networkCheck, networkFile, tcpConnect,redactor, eventosWindows, textoEventos, modsFromLog, javaFrom, ramMb, tailLines, foldRepeats, gpusFrom, pendingHsErr, readSeen, writeSeen }
