const { test } = require('node:test')
const assert = require('node:assert')
const crypto = require('crypto')
const { assinaturaConfere, lerManifesto } = require('../app/assets/js/core/conteudo')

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
