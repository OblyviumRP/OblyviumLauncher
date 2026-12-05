const { test } = require('node:test')
const assert = require('node:assert')
const crypto = require('crypto')
const { assinaturaConfere, lerManifesto, lerRede } = require('../app/assets/js/core/conteudo')

test('manifesto lido com caminhos e hashes', () => {
    const a = 'a'.repeat(64)
    const arquivos = lerManifesto('oblyvium-manifesto 1\ncanal release\ncriado 1\nnivel 1\narquivo ' + a + ' 3 modelos/x.obm\n')
    assert.deepStrictEqual(arquivos, [{ sha256: a, tamanho: 3, caminho: 'modelos/x.obm' }])
    assert.throws(() => lerManifesto('outra coisa'))
})

test('assinatura de chave estranha não confere', () => {
    const { privateKey } = crypto.generateKeyPairSync('ed25519')
    const dados = Buffer.from('conteudo')
    const assinatura = crypto.sign(null, dados, privateKey).toString('base64')
    assert.strictEqual(assinaturaConfere(dados, assinatura), false)
})

test('lista do pack da rede lida com o pack e os hashes cobertos', () => {
    const a = 'b'.repeat(64)
    const rede = lerRede('oblyvium-rede 1\npack ' + a + ' 10\ncobre ' + 'c'.repeat(40) + '\ncobre ' + 'd'.repeat(40) + '\n')
    assert.deepStrictEqual(rede, { pack: { sha256: a, tamanho: 10 }, cobre: ['c'.repeat(40), 'd'.repeat(40)] })
    assert.throws(() => lerRede('oblyvium-rede 1\ncobre ' + 'c'.repeat(40)))
    assert.throws(() => lerRede('oblyvium-manifesto 1\n'))
})

test('assinatura do pack da rede só confere com a chave da rede', () => {
    const { privateKey, publicKey } = crypto.generateKeyPairSync('ed25519')
    const dados = Buffer.from('oblyvium-rede 1')
    const assinatura = crypto.sign(null, dados, privateKey).toString('base64')
    const publica = publicKey.export({ format: 'der', type: 'spki' }).toString('base64')
    assert.strictEqual(assinaturaConfere(dados, assinatura, [publica]), true)
    assert.strictEqual(assinaturaConfere(dados, assinatura), false)
})
