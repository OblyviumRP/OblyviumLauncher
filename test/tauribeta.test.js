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
