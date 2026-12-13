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

module.exports = { PUBLIC_KEY, verifyMinisign }
