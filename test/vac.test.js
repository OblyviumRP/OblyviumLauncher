const test = require('node:test')
const assert = require('node:assert')

test('dados da prova: nonce e campos na ordem do site', () => {
    const { proofData } = require('../app/assets/js/vac')
    const nonce = Buffer.alloc(32, 7).toString('base64url')
    const d = proofData(nonce, { nick: 'Steve', type: 'pirate', fingerprint: 'f'.repeat(64), launcherVersion: '3.8.0' })
    assert.ok(d.subarray(0, 32).equals(Buffer.alloc(32, 7)))
    assert.strictEqual(d.subarray(32).toString(), `\nSteve\npirate\n${'f'.repeat(64)}\n3.8.0`)
    const semImpressao = proofData(nonce, { nick: 'Steve', type: 'pirate', launcherVersion: '4.2.0' })
    assert.strictEqual(semImpressao.subarray(32).toString(), '\nSteve\npirate\n\n4.2.0')
})

test('falha de ticket vira motivo para o jogador', () => {
    const { ticketFailure } = require('../app/assets/js/vac')
    const http = (statusCode, error) => ({ response: { statusCode, body: { error } } })
    assert.strictEqual(ticketFailure(new Error('ECONNREFUSED')).code, 'REDE')
    assert.strictEqual(ticketFailure(http(426, { code: 'LAUNCHER_DESATUALIZADO', message: 'x' })).code, 'LAUNCHER_DESATUALIZADO')
    assert.strictEqual(ticketFailure(http(403, { code: 'FORBIDDEN', message: 'x' })).message, 'Entre de novo com a Microsoft para jogar.')
    assert.strictEqual(ticketFailure(http(429, { code: 'RATE_LIMITED', message: 'Aguarde um minuto.' })).message, 'Aguarde um minuto.')
    assert.strictEqual(ticketFailure(http(502, undefined)).code, 'HTTP_502')
})

test('módulo nativo de release não carrega fora do launcher', { skip: !require('fs').existsSync(require('../app/assets/js/vac').PROVER_PATH) }, () => {
    const { PROVER_PATH } = require('../app/assets/js/vac')
    assert.throws(() => require(PROVER_PATH), /vac_release fora do launcher/)
})

test('pacote do VacOblyvium vira dois jars com nome aleatório', () => {
    const fs = require('fs')
    const os = require('os')
    const path = require('path')
    const { unpackVac } = require('../app/assets/js/vac')
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'vac-teste-'))
    try {
        const len = Buffer.alloc(4)
        len.writeUInt32BE(3)
        const bundle = path.join(tmp, 'vac.bin')
        fs.writeFileSync(bundle, Buffer.concat([len, Buffer.from('AGE'), Buffer.from('MODJAR')]))
        const prover = { abrir: b => Buffer.from(b) }
        const dir = path.join(tmp, 'natives')
        const vac = unpackVac(dir, prover, bundle)
        assert.strictEqual(fs.readFileSync(vac.agent, 'utf8'), 'AGE')
        assert.strictEqual(fs.readFileSync(vac.mod, 'utf8'), 'MODJAR')
        assert.match(path.basename(vac.agent), /^[0-9a-f]{16}\.jar$/)
        assert.notStrictEqual(vac.agent, vac.mod)
        assert.strictEqual(unpackVac(dir, null, bundle), null)
        assert.strictEqual(unpackVac(dir, prover, path.join(tmp, 'falta.bin')), null)
    } finally {
        fs.rmSync(tmp, { recursive: true, force: true })
    }
})

test('último ticket vale com o site fora do ar só para o mesmo nick e versão, longe de vencer', () => {
    const fs = require('fs')
    const os = require('os')
    const path = require('path')
    const vac = path.resolve(__dirname, '../app/assets/js/vac.js')
    const recarregar = () => {
        delete require.cache[vac]
        return require(vac)
    }
    const { version } = require('../package.json')
    const cofre = {
        isEncryptionAvailable: () => true,
        encryptString: s => Buffer.from([...Buffer.from(s)].map(b => b ^ 0x5a)),
        decryptString: b => Buffer.from([...b].map(x => x ^ 0x5a)).toString()
    }
    const semCofre = { ...cofre, isEncryptionAvailable: () => false }
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'vac-ticket-'))
    try {
        const file = path.join(tmp, 'vac-ticket.bin')
        const now = 1_000_000_000
        const make = (payload) => ({ ticket: `${Buffer.from(JSON.stringify(payload)).toString('base64url')}.assinatura`, key: 'CHAVE' })
        assert.strictEqual(recarregar().cachedTicket(file, 'Steve', cofre, now), null)
        const ok = make({ nick: 'Steve', lv: version, exp: now / 1000 + 3600 })
        const mesmo = recarregar()
        mesmo.saveTicket(file, ok, cofre)
        assert.ok(!fs.readFileSync(file).includes('CHAVE'))
        assert.deepStrictEqual(mesmo.cachedTicket(file, 'steve', cofre, now), ok)
        assert.deepStrictEqual(recarregar().cachedTicket(file, 'steve', cofre, now), ok)
        assert.strictEqual(recarregar().cachedTicket(file, 'Alex', cofre, now), null)
        mesmo.saveTicket(file, make({ nick: 'Steve', lv: version, exp: now / 1000 + 60 }), cofre)
        assert.strictEqual(recarregar().cachedTicket(file, 'Steve', cofre, now), null)
        mesmo.saveTicket(file, make({ nick: 'Steve', lv: '0.0.1', exp: now / 1000 + 3600 }), cofre)
        assert.strictEqual(recarregar().cachedTicket(file, 'Steve', cofre, now), null)
        mesmo.saveTicket(file, ok, semCofre)
        assert.ok(!fs.existsSync(file))
        assert.deepStrictEqual(mesmo.cachedTicket(file, 'Steve', semCofre, now), ok)
    } finally {
        fs.rmSync(tmp, { recursive: true, force: true })
    }
})
