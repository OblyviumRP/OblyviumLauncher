const test = require('node:test')
const assert = require('node:assert')
const fs = require('fs-extra')
const os = require('os')
const path = require('path')
const CrashReport = require('../app/assets/js/crashreport')

test('falha ao abrir vai para o launcher.log e para o relatório com o motivo real', async () => {
    const dir = await fs.mkdtemp(path.join(os.tmpdir(), 'falha-'))
    const causa = new Error('EPERM: operation not permitted, rename')
    const erro = new Error('Erro Durante o Download de Arquivos')
    erro.cause = causa
    const falha = { contexto: 'Falha ao abrir o jogo', serverId: 'oblyvium-vulkan', titulo: 'Erro Durante o Download de Arquivos', mensagem: causa.message, detalhe: CrashReport.detalheDoErro(erro), em: Date.now() }
    await CrashReport.registrarFalha(dir, falha)
    const log = await fs.readFile(path.join(dir, 'launcher.log'), 'utf8')
    assert.match(log, /oblyvium-vulkan/)
    assert.match(log, /Causa: Error: EPERM/)
    const { files, system } = await CrashReport.launchFailureReport(dir, falha, { secrets: ['segredo'] })
    assert.deepStrictEqual(files.map(f => f.name), ['falha.txt', 'launcher.log'])
    assert.match(files[0].content, /EPERM: operation not permitted/)
    assert.strictEqual(system.java, 'desconhecido')
    await fs.remove(dir)
})
