const { test } = require('node:test')
const assert = require('node:assert')
const fs = require('fs')
const os = require('os')
const path = require('path')

const { seal, open } = require('../scripts/vac-artifact.cjs')

function tmp() {
    return fs.mkdtempSync(path.join(os.tmpdir(), 'vacartifact-'))
}

test('seal then open gives back the same files', () => {
    const src = tmp(), dst = tmp(), file = path.join(tmp(), 'vac-native.enc')
    fs.writeFileSync(path.join(src, 'release_key.h'), '#define K 1\n')
    fs.writeFileSync(path.join(src, 'vac.bin'), Buffer.from([0, 1, 2, 255]))
    seal(src, file, 'senha-longa')
    assert.ok(!fs.readFileSync(file).includes('#define K'))
    open(file, dst, 'senha-longa')
    assert.deepStrictEqual(fs.readdirSync(dst).sort(), ['release_key.h', 'vac.bin'])
    assert.strictEqual(fs.readFileSync(path.join(dst, 'release_key.h'), 'utf8'), '#define K 1\n')
    assert.deepStrictEqual([...fs.readFileSync(path.join(dst, 'vac.bin'))], [0, 1, 2, 255])
})

test('wrong passphrase is refused and writes nothing', () => {
    const src = tmp(), dst = path.join(tmp(), 'out'), file = path.join(tmp(), 'vac-native.enc')
    fs.writeFileSync(path.join(src, 'vac.bin'), 'x')
    seal(src, file, 'certa')
    assert.throws(() => open(file, dst, 'errada'))
    assert.ok(!fs.existsSync(dst))
})

test('empty passphrase is refused', () => {
    const src = tmp()
    assert.throws(() => seal(src, path.join(src, 'x.enc'), ''), /VAC_ARTIFACT_PASSPHRASE/)
})

test('a subfolder is refused instead of being dropped', () => {
    const src = tmp()
    fs.mkdirSync(path.join(src, 'sub'))
    assert.throws(() => seal(src, path.join(tmp(), 'x.enc'), 'p'), /sub/)
})
