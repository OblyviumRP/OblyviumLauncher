// Invite to the 6.0 (Tauri) beta: reads its feed and checks the installer with the
// same minisign key the 6.0 updater trusts. The 5.x stays installed (Fase 7 moves the data).
const crypto = require('crypto')
const blake = require('blakejs')

// src-tauri/tauri.conf.json (plugins.updater.pubkey) of the 6.0.
const PUBLIC_KEY = 'dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDQ5RTNBOTZGRjQ5ODgzRDAKUldUUWc1ajBiNm5qU2VjMXVhQ3BVNUNrcTk4OU51dzhFMk9iQmE0K2JkREJuVUVVRXlCOStsSzEK'

const SPKI_ED25519 = Buffer.from('302a300506032b6570032100', 'hex')

// Lines of a minisign file that tauri stores base64-encoded.
function lines(b64) {
    return Buffer.from(b64, 'base64').toString('utf8').split('\n').map(l => l.replace(/\r$/, ''))
}

// Same checks as tauri-plugin-updater 2.14.1: prehashed ED only, key id, global signature
// over the trusted comment, and the comment's version equal to the announced one.
function verifyMinisign(data, signatureB64, publicKeyB64, version) {
    const pk = Buffer.from(lines(publicKeyB64)[1] || '', 'base64')
    if(pk.length !== 42 || pk.subarray(0, 2).toString() !== 'Ed') throw new Error('bad public key')
    const key = crypto.createPublicKey({ key: Buffer.concat([SPKI_ED25519, pk.subarray(10)]), format: 'der', type: 'spki' })

    const [, sigLine, trustedLine, globalLine] = lines(signatureB64)
    const sig = Buffer.from(sigLine || '', 'base64')
    if(sig.length !== 74) throw new Error('bad signature file')
    if(sig.subarray(0, 2).toString() !== 'ED') throw new Error('unsupported signature algorithm')
    if(!sig.subarray(2, 10).equals(pk.subarray(2, 10))) throw new Error('signature made by another key')
    if(!trustedLine || !trustedLine.startsWith('trusted comment: ')) throw new Error('bad signature file')
    const trusted = trustedLine.slice('trusted comment: '.length)
    const raw = sig.subarray(10)

    if(!crypto.verify(null, Buffer.from(blake.blake2b(data, null, 64)), key, raw)) throw new Error('signature does not match the file')
    const global = Buffer.from(globalLine || '', 'base64')
    if(!crypto.verify(null, Buffer.concat([raw, Buffer.from(trusted)]), key, global)) throw new Error('trusted comment was changed')
    const signed = trusted.split('\t').find(f => f.startsWith('version:'))
    if(signed == null || signed.slice('version:'.length) !== version) throw new Error(`signed version ${signed} is not ${version}`)
}

const FEED_URL = 'https://launcher.oblyvium.com.br/updates/latest-tauri-beta.json'
const FEED_ORIGIN = 'https://launcher.oblyvium.com.br'
const MAX_BYTES = 300 * 1024 * 1024
const BAD_SIGNATURE = 'O instalador do beta não passou na conferência. Tente de novo mais tarde.'
const DOWNLOAD_FAILED = 'Não foi possível baixar o beta. Tente de novo mais tarde.'

function platformKey(platform, arch) {
    if(arch !== 'x64') return null
    return { win32: 'windows-x86_64', linux: 'linux-x86_64' }[platform] || null
}

function fromOrigin(url, origin) {
    try {
        const u = new URL(url)
        return u.origin === origin && !u.username && !u.password
    } catch { return false }
}

const validVersion = (v) => typeof v === 'string' && /^\d+\.\d+\.\d+-beta\.\d+$/.test(v)

function pickEntry(feed, key) {
    const entry = feed?.platforms?.[key]
    if(!validVersion(feed?.version) || typeof entry?.url !== 'string' || typeof entry?.signature !== 'string') return null
    if(!fromOrigin(entry.url, FEED_ORIGIN)) return null
    return { version: feed.version, url: entry.url, signature: entry.signature }
}

async function fetchFeed() {
    const got = require('got')
    return (await got.get(FEED_URL, { responseType: 'json', timeout: 10000, retry: 0 })).body
}

// null when there is nothing to offer, including a feed that is down or broken.
async function checkInvite({ fetchJson = fetchFeed, platform = process.platform, arch = process.arch } = {}) {
    try {
        const feed = await fetchJson()
        if(!validVersion(feed?.version)) return null
        const key = platformKey(platform, arch)
        if(key == null) return { kind: 'site', version: feed.version }
        const entry = pickEntry(feed, key)
        return entry && { kind: 'install', version: entry.version }
    } catch(err) {
        console.warn('[tauribeta] feed:', err.message)
        return null
    }
}

// Downloads to dest.part, checks the signature and only then moves it to dest.
// origin/publicKey exist for the tests (local server, own key).
async function downloadVerified(entry, dest, onProgress, { origin = FEED_ORIGIN, publicKey = PUBLIC_KEY } = {}) {
    const fs = require('fs-extra')
    const got = require('got')
    const { pipeline } = require('stream/promises')
    if(!fromOrigin(entry.url, origin)) throw new Error(DOWNLOAD_FAILED)
    const part = `${dest}.part`
    try {
        await fs.ensureDir(require('path').dirname(dest))
        const stream = got.stream(entry.url, {
            headers: { 'user-agent': 'OblyviumRP/OblyviumLauncher' },
            timeout: { lookup: 10000, connect: 15000, secureConnect: 15000, response: 30000, socket: 30000 },
            retry: 0,
            followRedirect: false // the feed points straight at the file; a redirect could leave the official host
        })
        stream.on('response', (res) => {
            if(res.statusCode !== 200) stream.destroy(new Error(`HTTP ${res.statusCode}`))
        })
        stream.on('response', (res) => {
            if(Number(res.headers['content-length']) > MAX_BYTES) stream.destroy(new Error('installer bigger than 300 MB'))
        })
        stream.on('downloadProgress', ({ transferred, percent }) => {
            if(transferred > MAX_BYTES) stream.destroy(new Error('installer bigger than 300 MB'))
            else onProgress(Math.floor(percent * 100))
        })
        await pipeline(stream, fs.createWriteStream(part))
    } catch(err) {
        await fs.remove(part).catch(() => {})
        console.warn('[tauribeta] download:', err.message)
        throw new Error(DOWNLOAD_FAILED)
    }
    try {
        // shortcut: reads the whole file to check it, switch to a stream if the installer passes 300 MB.
        verifyMinisign(await fs.readFile(part), entry.signature, publicKey, entry.version)
    } catch(err) {
        await fs.remove(part).catch(() => {})
        console.warn('[tauribeta] signature:', err.message)
        throw new Error(BAD_SIGNATURE)
    }
    try {
        await fs.move(part, dest, { overwrite: true })
    } catch(err) {
        await fs.remove(part).catch(() => {})
        console.warn('[tauribeta] move:', err.message)
        throw new Error(DOWNLOAD_FAILED)
    }
    onProgress(100)
    return dest
}

// Starts the installer apart from the 5.x and resolves once it is still alive after settleMs
// (or ended with code 0), so the 5.x only quits when something took its place.
function startInstaller(file, args = [], settleMs = 2000) {
    return new Promise((resolve, reject) => {
        const child = require('child_process').spawn(file, args, { detached: true, stdio: 'ignore' })
        const timer = setTimeout(() => { child.removeAllListeners(); child.unref(); resolve() }, settleMs)
        child.once('error', (err) => { clearTimeout(timer); reject(err) })
        child.once('exit', (code) => {
            clearTimeout(timer)
            if(code === 0) resolve()
            else reject(new Error(`installer exited with code ${code}`))
        })
    })
}

module.exports = { PUBLIC_KEY, FEED_URL, verifyMinisign, fetchFeed, platformKey, pickEntry, checkInvite, downloadVerified, startInstaller }
