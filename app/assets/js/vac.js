const crypto = require('crypto')
const fs = require('fs')
const path = require('path')
const got = require('got')
const { version } = require('../../../package.json')

// Host das APIs de máquina do site (o caminho antigo em oblyvium.com.br também funciona).
const TICKET_URL = process.env.OBLYVIUM_TICKET_URL || 'https://api.oblyvium.com.br/api/launcher/ticket'
const CHALLENGE_URL = `${TICKET_URL}/desafio`
const PROVER_PATH = path.join(__dirname, '..', 'native', 'vac_release.node')
const BUNDLE_PATH = path.join(__dirname, '..', 'native', 'vac.bin')
const TICKET_MARGIN_MS = 10 * 60 * 1000

let prover
function loadProver(){
    if(prover === undefined){
        try {
            prover = require(PROVER_PATH)
        } catch {
            prover = null
        }
    }
    return prover
}

function proofData(nonce, fields){
    return Buffer.concat([
        Buffer.from(nonce, 'base64url'),
        Buffer.from(`\n${fields.nick}\n${fields.type}\n${fields.fingerprint ?? ''}\n${fields.launcherVersion}`, 'utf8')
    ])
}

async function requestTicket(account, modpack = null, p = loadProver()){
    const premium = account.type === 'microsoft'
    const headers = { 'user-agent': `OblyviumRP/OblyviumLauncher/${version}` }
    const body = {
        nick: account.displayName,
        type: premium ? 'premium' : 'pirate',
        accessToken: premium ? account.accessToken : undefined,
        launcherVersion: version
    }
    if(modpack?.id && modpack?.version){
        body.modpack = modpack.id
        body.modpackVersion = modpack.version
    }
    if(p != null){
        const challenge = await got.post(CHALLENGE_URL, { headers, json: {}, timeout: 15000, retry: 0, responseType: 'json' })
        const { id, nonce } = challenge.body.data
        body.desafio = id
        body.prova = p.provar(proofData(nonce, body)).toString('base64url')
    }
    const res = await got.post(TICKET_URL, { headers, json: body, timeout: 15000, retry: 0, responseType: 'json' })
    return res.body.data
}

let reserva = null

function saveTicket(file, ticket, cofre){
    reserva = { ticket: ticket.ticket, key: ticket.key }
    try {
        if(cofre.isEncryptionAvailable()){
            fs.writeFileSync(file, cofre.encryptString(JSON.stringify(reserva)), { mode: 0o600 })
        } else {
            fs.rmSync(file, { force: true })
        }
    } catch {
        fs.rmSync(file, { force: true })
    }
}

function savedTicket(file, cofre){
    try {
        return JSON.parse(cofre.decryptString(fs.readFileSync(file)))
    } catch {
        return null
    }
}

function cachedTicket(file, nick, cofre, now = Date.now()){
    const saved = reserva ?? savedTicket(file, cofre)
    try {
        const p = JSON.parse(Buffer.from(saved.ticket.split('.')[0], 'base64url').toString('utf8'))
        const valid = p.nick.toLowerCase() === nick.toLowerCase() && p.lv === version && p.exp * 1000 > now + TICKET_MARGIN_MS
        return valid ? saved : null
    } catch {
        return null
    }
}

function unpackVac(dir, p = loadProver(), bundlePath = BUNDLE_PATH){
    if(p == null || typeof p.abrir !== 'function' || !fs.existsSync(bundlePath)) return null
    const plain = p.abrir(fs.readFileSync(bundlePath))
    const agentLength = plain.readUInt32BE(0)
    const file = () => path.join(dir, `${crypto.randomBytes(8).toString('hex')}.jar`)
    const vac = { agent: file(), mod: file() }
    fs.mkdirSync(dir, { recursive: true })
    fs.writeFileSync(vac.agent, plain.subarray(4, 4 + agentLength))
    fs.writeFileSync(vac.mod, plain.subarray(4 + agentLength))
    plain.fill(0)
    return vac
}

function ticketFailure(err){
    const status = err?.response?.statusCode
    const site = err?.response?.body?.error
    if(status == null){
        return { code: 'REDE', message: 'Não foi possível falar com o Oblyvium agora. Tente de novo em instantes.' }
    }
    if(site?.code === 'LAUNCHER_DESATUALIZADO'){
        return { code: site.code, message: 'Atualize o launcher para jogar. A atualização começa agora e o launcher reabre sozinho.' }
    }
    if(site?.code === 'FORBIDDEN'){
        return { code: site.code, message: 'Entre de novo com a Microsoft para jogar.' }
    }
    if(site?.message && status < 500){
        return { code: site.code ?? `HTTP_${status}`, message: site.message }
    }
    return { code: `HTTP_${status}`, message: 'Não foi possível falar com o Oblyvium agora. Tente de novo em instantes.' }
}

module.exports = { proofData, requestTicket, saveTicket, cachedTicket, ticketFailure, unpackVac, PROVER_PATH, BUNDLE_PATH }
