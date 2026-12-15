const { test } = require('node:test')
const assert = require('node:assert/strict')
const crypto = require('crypto')
const blake = require('blakejs')

const { verifyMinisign, PUBLIC_KEY } = require('../app/assets/js/tauribeta')

const b64 = (b) => Buffer.from(b).toString('base64')

// Builds a key pair in the same text form as the tauri signer (base64 of the minisign file).
function makeKey(keyId = crypto.randomBytes(8)) {
    const { publicKey, privateKey } = crypto.generateKeyPairSync('ed25519')
    const raw = publicKey.export({ format: 'der', type: 'spki' }).subarray(-32)
    const pub = Buffer.concat([Buffer.from('Ed'), keyId, raw])
    const text = `untrusted comment: minisign public key: ${Buffer.from(keyId).reverse().toString('hex').toUpperCase()}\n${b64(pub)}\n`
    return { privateKey, keyId, publicB64: b64(text) }
}

function signMinisign(data, privateKey, keyId, trustedComment, alg = 'ED') {
    const digest = alg === 'ED' ? Buffer.from(blake.blake2b(data, null, 64)) : data
    const sig = crypto.sign(null, digest, privateKey)
    const global = crypto.sign(null, Buffer.concat([sig, Buffer.from(trustedComment)]), privateKey)
    const text = 'untrusted comment: signature from tauri secret key\n'
        + b64(Buffer.concat([Buffer.from(alg), keyId, sig])) + '\n'
        + `trusted comment: ${trustedComment}\n`
        + b64(global) + '\n'
    return b64(text)
}

const data = Buffer.from('instalador do beta')
const comment = 'timestamp:1\tfile:x\tversion:6.0.0-beta.6'

test('valid_signature_passes', () => {
    const k = makeKey()
    verifyMinisign(data, signMinisign(data, k.privateKey, k.keyId, comment), k.publicB64, '6.0.0-beta.6')
})

test('tampered_file_fails', () => {
    const k = makeKey()
    const sig = signMinisign(data, k.privateKey, k.keyId, comment)
    assert.throws(() => verifyMinisign(Buffer.from('outro arquivo'), sig, k.publicB64, '6.0.0-beta.6'))
})

test('other_key_id_fails', () => {
    const k = makeKey()
    const sig = signMinisign(data, k.privateKey, crypto.randomBytes(8), comment)
    assert.throws(() => verifyMinisign(data, sig, k.publicB64, '6.0.0-beta.6'), /key/)
})

test('legacy_Ed_algorithm_fails', () => {
    const k = makeKey()
    const sig = signMinisign(data, k.privateKey, k.keyId, comment, 'Ed')
    assert.throws(() => verifyMinisign(data, sig, k.publicB64, '6.0.0-beta.6'), /algorithm/)
})

test('tampered_trusted_comment_fails', () => {
    const k = makeKey()
    const text = Buffer.from(signMinisign(data, k.privateKey, k.keyId, comment), 'base64').toString()
    const forged = b64(text.replace('version:6.0.0-beta.6', 'version:6.0.0-beta.9'))
    assert.throws(() => verifyMinisign(data, forged, k.publicB64, '6.0.0-beta.9'))
})

test('version_mismatch_fails', () => {
    const k = makeKey()
    const sig = signMinisign(data, k.privateKey, k.keyId, comment)
    assert.throws(() => verifyMinisign(data, sig, k.publicB64, '6.0.0-beta.7'), /version/)
})

test('missing_version_fails', () => {
    const k = makeKey()
    const sig = signMinisign(data, k.privateKey, k.keyId, 'timestamp:1\tfile:x')
    assert.throws(() => verifyMinisign(data, sig, k.publicB64, '6.0.0-beta.6'), /version/)
})

test('blake2b512_matches_rfc7693', () => {
    const hex = Buffer.from(blake.blake2b(Buffer.from('abc'), null, 64)).toString('hex')
    assert.ok(hex.startsWith('ba80a53f981c4d0d6a2797b69f12f6e9'))
})

test('public_key_constant_parses', () => {
    const [commentLine, keyLine] = Buffer.from(PUBLIC_KEY, 'base64').toString().split('\n')
    assert.ok(commentLine.endsWith('49E3A96FF49883D0'))
    const raw = Buffer.from(keyLine, 'base64')
    assert.equal(raw.length, 42)
    assert.equal(raw.subarray(0, 2).toString(), 'Ed')
    assert.equal(Buffer.from(raw.subarray(2, 10)).reverse().toString('hex').toUpperCase(), '49E3A96FF49883D0')
})

const fs = require('fs')
const os = require('os')
const path = require('path')
const http = require('http')
const { platformKey, pickEntry, checkInvite, downloadVerified } = require('../app/assets/js/tauribeta')

test('platformKey', () => {
    assert.equal(platformKey('win32', 'x64'), 'windows-x86_64')
    assert.equal(platformKey('linux', 'x64'), 'linux-x86_64')
    assert.equal(platformKey('darwin', 'arm64'), null)
    assert.equal(platformKey('win32', 'arm64'), null)
})

const feedWith = (url, version = '6.0.0-beta.6') => ({ version, platforms: { 'windows-x86_64': { url, signature: 'c2ln' } } })
const goodUrl = 'https://launcher.oblyvium.com.br/updates/tauri/beta/setup.exe'

test('pickEntry_accepts_the_official_host', () => {
    assert.deepEqual(pickEntry(feedWith(goodUrl), 'windows-x86_64'), { version: '6.0.0-beta.6', url: goodUrl, signature: 'c2ln' })
})

test('pickEntry_refuses_anything_else', () => {
    assert.equal(pickEntry(feedWith('http://launcher.oblyvium.com.br/updates/x.exe'), 'windows-x86_64'), null)
    assert.equal(pickEntry(feedWith('https://evil.example/x.exe'), 'windows-x86_64'), null)
    assert.equal(pickEntry(feedWith('https://u@launcher.oblyvium.com.br/x.exe'), 'windows-x86_64'), null)
    assert.equal(pickEntry(feedWith(goodUrl, '6.0.0'), 'windows-x86_64'), null)
    assert.equal(pickEntry(feedWith(goodUrl), 'linux-x86_64'), null)
    assert.equal(pickEntry(null, 'windows-x86_64'), null)
})

test('checkInvite_returns_null_when_the_feed_fails', async () => {
    assert.equal(await checkInvite({ fetchJson: async () => { throw new Error('offline') }, platform: 'win32', arch: 'x64' }), null)
    assert.equal(await checkInvite({ fetchJson: async () => 'not json', platform: 'win32', arch: 'x64' }), null)
})

test('checkInvite_gives_install_on_windows', async () => {
    assert.deepEqual(await checkInvite({ fetchJson: async () => feedWith(goodUrl), platform: 'win32', arch: 'x64' }), { kind: 'install', version: '6.0.0-beta.6' })
})

test('checkInvite_gives_site_on_mac', async () => {
    assert.deepEqual(await checkInvite({ fetchJson: async () => feedWith(goodUrl), platform: 'darwin', arch: 'arm64' }), { kind: 'site', version: '6.0.0-beta.6' })
})

// Serves `body` (or a fake huge Content-Length) on 127.0.0.1 for the download tests.
async function serve(t, body, { hugeLength = false } = {}) {
    const server = http.createServer((req, res) => {
        if(hugeLength) { res.writeHead(200, { 'Content-Length': String(300 * 1024 * 1024 + 1) }); res.write('x'); return }
        res.end(body)
    })
    await new Promise(r => server.listen(0, '127.0.0.1', r))
    t.after(() => { server.closeAllConnections(); server.close() })
    return `http://127.0.0.1:${server.address().port}`
}

function tmpDest() {
    return path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'tauribeta-')), 'beta.exe')
}

test('downloadVerified_writes_the_verified_file', async (t) => {
    const k = makeKey()
    const origin = await serve(t, data)
    const entry = { version: '6.0.0-beta.6', url: `${origin}/b.exe`, signature: signMinisign(data, k.privateKey, k.keyId, comment) }
    const dest = tmpDest()
    const seen = []
    assert.equal(await downloadVerified(entry, dest, p => seen.push(p), { origin, publicKey: k.publicB64 }), dest)
    assert.deepEqual(fs.readFileSync(dest), data)
    assert.ok(!fs.existsSync(dest + '.part'))
    assert.equal(seen.at(-1), 100)
})

test('downloadVerified_removes_the_part_on_a_bad_signature', async (t) => {
    const k = makeKey()
    const origin = await serve(t, Buffer.from('trocado no caminho'))
    const entry = { version: '6.0.0-beta.6', url: `${origin}/b.exe`, signature: signMinisign(data, k.privateKey, k.keyId, comment) }
    const dest = tmpDest()
    await assert.rejects(downloadVerified(entry, dest, () => {}, { origin, publicKey: k.publicB64 }),
        { message: 'O instalador do beta não passou na conferência. Tente de novo mais tarde.' })
    assert.ok(!fs.existsSync(dest))
    assert.ok(!fs.existsSync(dest + '.part'))
})

test('downloadVerified_replaces_an_existing_file', async (t) => {
    const k = makeKey()
    const origin = await serve(t, data)
    const entry = { version: '6.0.0-beta.6', url: `${origin}/b.exe`, signature: signMinisign(data, k.privateKey, k.keyId, comment) }
    const dest = tmpDest()
    fs.writeFileSync(dest, 'beta antigo')
    await downloadVerified(entry, dest, () => {}, { origin, publicKey: k.publicB64 })
    assert.deepEqual(fs.readFileSync(dest), data)
})

test('downloadVerified_refuses_more_than_300_MB', async (t) => {
    const k = makeKey()
    const origin = await serve(t, null, { hugeLength: true })
    const entry = { version: '6.0.0-beta.6', url: `${origin}/b.exe`, signature: signMinisign(data, k.privateKey, k.keyId, comment) }
    const dest = tmpDest()
    await assert.rejects(downloadVerified(entry, dest, () => {}, { origin, publicKey: k.publicB64 }))
    assert.ok(!fs.existsSync(dest))
    assert.ok(!fs.existsSync(dest + '.part'))
})

test('downloadVerified_refuses_a_url_outside_the_origin', async () => {
    const entry = { version: '6.0.0-beta.6', url: 'https://evil.example/b.exe', signature: 'c2ln' }
    await assert.rejects(downloadVerified(entry, tmpDest(), () => {}))
})

const { startInstaller } = require('../app/assets/js/tauribeta')

test('downloadVerified_refuses_a_redirect_to_another_host', async (t) => {
    const k = makeKey()
    const other = await serve(t, data)
    const server = http.createServer((req, res) => { res.writeHead(302, { Location: `${other}/b.exe` }); res.end() })
    await new Promise(r => server.listen(0, '127.0.0.1', r))
    t.after(() => server.close())
    const origin = `http://127.0.0.1:${server.address().port}`
    const entry = { version: '6.0.0-beta.6', url: `${origin}/b.exe`, signature: signMinisign(data, k.privateKey, k.keyId, comment) }
    const dest = tmpDest()
    await assert.rejects(downloadVerified(entry, dest, () => {}, { origin, publicKey: k.publicB64 }))
    assert.ok(!fs.existsSync(dest))
    assert.ok(!fs.existsSync(dest + '.part'))
})

test('downloadVerified_removes_the_part_when_the_final_move_fails', async (t) => {
    const k = makeKey()
    const origin = await serve(t, data)
    const entry = { version: '6.0.0-beta.6', url: `${origin}/b.exe`, signature: signMinisign(data, k.privateKey, k.keyId, comment) }
    const dest = tmpDest()
    fs.mkdirSync(dest)
    fs.writeFileSync(path.join(dest, 'busy'), 'x')
    await assert.rejects(downloadVerified(entry, dest, () => {}, { origin, publicKey: k.publicB64 }))
    assert.ok(!fs.existsSync(dest + '.part'))
})

test('startInstaller_rejects_when_it_dies_at_once', async () => {
    await assert.rejects(startInstaller(process.execPath, ['-e', 'process.exit(3)'], 1500))
})

test('startInstaller_resolves_while_it_keeps_running', async () => {
    await startInstaller(process.execPath, ['-e', 'setTimeout(() => {}, 3000)'], 500)
})

test('startInstaller_rejects_a_missing_file', async () => {
    await assert.rejects(startInstaller(path.join(os.tmpdir(), 'nao-existe-beta.exe'), [], 500))
})
