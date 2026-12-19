// Encrypts the vac-native folder (release key + VAC bundle) before it goes to a
// GitHub artifact: the repository is public, so any signed-in user could download
// it in plain form. AES-256-GCM with a scrypt key from VAC_ARTIFACT_PASSPHRASE.
// Usage: node scripts/vac-artifact.cjs seal <dir> <file> | open <file> <dir>
const crypto = require('crypto')
const fs = require('fs')
const path = require('path')

function key(passphrase, salt) {
    if (!passphrase) throw new Error('Secret VAC_ARTIFACT_PASSPHRASE is empty or missing.')
    return crypto.scryptSync(passphrase, salt, 32)
}

function seal(dir, file, passphrase) {
    const files = {}
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
        if (!entry.isFile()) throw new Error(`${entry.name} in ${dir} is not a file: only a flat folder can be sealed.`)
        files[entry.name] = fs.readFileSync(path.join(dir, entry.name)).toString('base64')
    }
    const salt = crypto.randomBytes(16), iv = crypto.randomBytes(12)
    const cipher = crypto.createCipheriv('aes-256-gcm', key(passphrase, salt), iv)
    const body = Buffer.concat([cipher.update(JSON.stringify(files)), cipher.final()])
    fs.writeFileSync(file, Buffer.concat([salt, iv, cipher.getAuthTag(), body]))
}

function open(file, dir, passphrase) {
    const data = fs.readFileSync(file)
    const decipher = crypto.createDecipheriv('aes-256-gcm', key(passphrase, data.subarray(0, 16)), data.subarray(16, 28))
    decipher.setAuthTag(data.subarray(28, 44))
    // final() throws on a wrong passphrase or a changed file, before anything is written.
    const files = JSON.parse(Buffer.concat([decipher.update(data.subarray(44)), decipher.final()]).toString())
    fs.mkdirSync(dir, { recursive: true })
    for (const [name, b64] of Object.entries(files)) {
        fs.writeFileSync(path.join(dir, path.basename(name)), Buffer.from(b64, 'base64'))
    }
}

module.exports = { seal, open }

if (require.main === module) {
    const [cmd, a, b] = process.argv.slice(2)
    const passphrase = process.env.VAC_ARTIFACT_PASSPHRASE
    try {
        if (cmd === 'seal') seal(a, b, passphrase)
        else if (cmd === 'open') open(a, b, passphrase)
        else throw new Error('Usage: vac-artifact.cjs seal <dir> <file> | open <file> <dir>')
    } catch (e) {
        console.error(`::error::${e.message}`)
        process.exit(1)
    }
}
