const { test } = require('node:test')
const assert = require('node:assert')
const fs = require('fs-extra')
const os = require('os')
const path = require('path')
const CrashReport = require('../app/assets/js/crashreport')

test('redactor tira token, pasta do usuário e variáveis de ambiente', () => {
    const redact = CrashReport.redactor(['eyJsecretToken123'], 'C:\\Users\\Fulano', 'Fulano')
    const out = redact([
        'java_command: net.minecraft.client.main.Main --username Steve --accessToken eyJsecretToken123 --uuid x',
        'Arquivo em C:\\Users\\Fulano\\AppData\\Roaming\\.OblyviumLauncher\\instances\\a',
        'outro em c:/users/fulano/Desktop',
        'Também D:\\Users\\Fulano\\x',
        'USERNAME=Fulano',
        'Fulano entrou no jogo'
    ].join('\n'))
    assert.ok(!out.includes('eyJsecretToken123'))
    assert.match(out, /--accessToken \[oculto\]/)
    assert.match(out, /%USERPROFILE%\\AppData/)
    assert.match(out, /%USERPROFILE%\/Desktop/)
    assert.match(out, /D:\\Users\\\[oculto\]\\x/)
    assert.match(out, /^USERNAME=\[oculto\]$/m)
    assert.match(out, /^Fulano entrou no jogo$/m)
})

test('modsFromLog pega só os mods de primeiro nível do Fabric', () => {
    const log = '[main/INFO]: Loading 3 mods:\n\t- fabric-api 0.130.0\n\t   |-- fabric-api-base 1.0\n\t- java 25\n\t- sodium 0.7.0\n[main/INFO]: outro'
    assert.deepStrictEqual(CrashReport.modsFromLog(log), ['fabric-api 0.130.0', 'java 25', 'sodium 0.7.0'])
    assert.deepStrictEqual(CrashReport.modsFromLog('nada'), [])
})

test('ramMb e javaFrom', () => {
    assert.strictEqual(CrashReport.ramMb('6G'), 6144)
    assert.strictEqual(CrashReport.ramMb('3072M'), 3072)
    assert.strictEqual(CrashReport.ramMb(null), 0)
    assert.strictEqual(CrashReport.javaFrom(['\tJava Version: 25.0.1, Eclipse Adoptium']), '25.0.1, Eclipse Adoptium')
    assert.strictEqual(CrashReport.javaFrom(['# JRE version: OpenJDK (25.0.1+8)']), 'OpenJDK (25.0.1+8)')
    assert.strictEqual(CrashReport.javaFrom(['x']), 'desconhecido')
})

test('collect junta crash report, hs_err e o fim do latest.log', async () => {
    const dir = await fs.mkdtemp(path.join(os.tmpdir(), 'crash-'))
    try {
        const startedAt = Date.now() - 1000
        await fs.outputFile(path.join(dir, 'crash-reports', 'crash-1.txt'), 'Description: boom\n\tJava Version: 25\n')
        await fs.outputFile(path.join(dir, 'hs_err_pid42.log'), '# EXCEPTION_ACCESS_VIOLATION\n')
        await fs.outputFile(path.join(dir, 'logs', 'latest.log'), Array.from({ length: 2000 }, (_, i) => `linha ${i}`).join('\n'))
        const r = await CrashReport.collect({ gameDir: dir, crashReport: path.join(dir, 'crash-reports', 'crash-1.txt'), startedAt, maxRam: '4G', secrets: [] })
        assert.deepStrictEqual(r.files.map(f => f.name), ['crash-1.txt', 'hs_err_pid42.log', 'latest.log'])
        const log = r.files[2].content
        assert.ok(log.startsWith('[... início cortado ...]'))
        assert.ok(log.endsWith('linha 1999'))
        assert.ok(!log.includes('linha 499\n'))
        assert.strictEqual(r.system.java, '25')
        assert.strictEqual(r.system.maxRamMb, 4096)
    } finally {
        await fs.remove(dir)
    }
})

test('collect pega o hs_err do jogo na pasta temporária quando não há na instância', async () => {
    const dir = await fs.mkdtemp(path.join(os.tmpdir(), 'crash-'))
    try {
        const game = path.join(dir, 'jogo')
        const tmp = path.join(dir, 'tmp')
        const startedAt = Date.now() - 1000
        await fs.outputFile(path.join(game, 'logs', 'latest.log'), 'linha')
        await fs.outputFile(path.join(tmp, 'hs_err_pid7.log'), '# EXCEPTION_ACCESS_VIOLATION\njava_command: net.fabricmc.loader.impl.launch.knot.KnotClient\n')
        const r = await CrashReport.collect({ gameDir: game, crashReport: null, startedAt, maxRam: '4G', tmpDir: tmp })
        assert.deepStrictEqual(r.files.map(f => f.name), ['hs_err_pid7.log', 'latest.log'])
        await fs.outputFile(path.join(tmp, 'hs_err_pid7.log'), '# EXCEPTION_ACCESS_VIOLATION\njava_command: outro.Programa\n')
        const outro = await CrashReport.collect({ gameDir: game, crashReport: null, startedAt, maxRam: '4G', tmpDir: tmp })
        assert.deepStrictEqual(outro.files.map(f => f.name), ['latest.log'])
    } finally {
        await fs.remove(dir)
    }
})

test('collect junta o arquivo de travamento do vigia', async () => {
    const dir = await fs.mkdtemp(path.join(os.tmpdir(), 'crash-'))
    try {
        const startedAt = Date.now() - 1000
        await fs.outputFile(path.join(dir, 'logs', 'latest.log'), 'linha')
        await fs.outputFile(path.join(dir, 'travamentos', 'travamento-20261128-031500.txt'), 'Oblyvium Vigia: o jogo ficou 10 s sem desenhar um quadro.\n"Render thread" id=1 RUNNABLE\n')
        const r = await CrashReport.collect({ gameDir: dir, crashReport: null, startedAt, maxRam: '4G', tmpDir: path.join(dir, 'tmp') })
        assert.deepStrictEqual(r.files.map(f => f.name), ['travamento-20261128-031500.txt', 'latest.log'])
    } finally {
        await fs.remove(dir)
    }
})

test('gpusFrom pega nome, fabricante e driver e ignora o render por software', () => {
    const gpus = CrashReport.gpusFrom([
        { vendorId: 0x10de, deviceId: 0x2d83, deviceString: 'NVIDIA GeForce RTX 5050', driverVersion: '32.0.16.1742' },
        { vendorId: 0x1414, deviceId: 0x8c, deviceString: 'Microsoft Basic Render Driver', driverVersion: '10.0' },
        { vendorId: 0x1002, deviceId: 0x73bf }
    ])
    assert.deepStrictEqual(gpus, [
        { name: 'NVIDIA GeForce RTX 5050', vendor: 'NVIDIA', driver: '32.0.16.1742' },
        { name: '0x1002:0x73bf', vendor: 'AMD', driver: '' }
    ])
    assert.deepStrictEqual(CrashReport.gpusFrom(null), [])
})

test('crash pendente: hs_err mais novo das instâncias e perfis, depois do visto', async () => {
    const { pendingHsErr, readSeen, writeSeen } = CrashReport
    const root = fs.mkdtempSync(path.join(os.tmpdir(), 'crash-pendente-'))
    try {
        const now = Date.now()
        const put = (dir, name, ageMs) => {
            fs.mkdirSync(dir, { recursive: true })
            const f = path.join(dir, name)
            fs.writeFileSync(f, '# insufficient memory')
            const t = (now - ageMs) / 1000
            fs.utimesSync(f, t, t)
        }
        const inst = path.join(root, 'instances')
        put(path.join(inst, 'oblyvium-26.3'), 'hs_err_pid1.log', 60 * 60 * 1000)
        put(path.join(inst, '.perfis', 'pvp', 'oblyviumvulkan-26.3'), 'hs_err_pid2.log', 10 * 60 * 1000)
        put(path.join(inst, 'velho'), 'hs_err_pid3.log', 3 * 24 * 60 * 60 * 1000)
        const found = await pendingHsErr(inst, null, now)
        assert.strictEqual(found.serverId, 'oblyviumvulkan-26.3')
        assert.strictEqual(path.basename(found.file), 'hs_err_pid2.log')
        assert.strictEqual(await pendingHsErr(inst, now - 5 * 60 * 1000, now), null)
        assert.strictEqual(await readSeen(root), null)
        await writeSeen(root, 1234)
        assert.strictEqual(await readSeen(root), 1234)
    } finally {
        fs.rmSync(root, { recursive: true, force: true })
    }
})

test('linhas repetidas em sequência viram uma só e o começo do log sobrevive', () => {
    const oom = s => `[14:52:${s}] [Render thread/INFO]: OpenGL debug message: GL_OUT_OF_MEMORY`
    const log = ['[14:50:01] [Render thread/ERROR]: causa', ...Array.from({ length: 3000 }, (_, i) => oom(String(i % 60).padStart(2, '0'))), '[14:53:00] fim'].join('\r\n')
    const out = CrashReport.tailLines(log)
    assert.deepStrictEqual(out.split('\n'), ['[14:50:01] [Render thread/ERROR]: causa', oom('00'), '[... linha repetida mais 2999 vezes ...]', '[14:53:00] fim'])
    assert.deepStrictEqual(CrashReport.foldRepeats(['a', 'a', '', '', 'b']), ['a', '[... linha repetida mais 1 vezes ...]', '', '', 'b'])
})

test('eventos do Windows: só os do java entram, e fora do Windows não roda nada', async () => {
    const json = JSON.stringify([
        { hora: '2026-11-28T21:28:40-03:00', id: 1002, fonte: 'Application Hang', texto: 'O programa javaw.exe versão 25.0.4.1 parou de interagir com o Windows e foi fechado.' },
        { hora: '2026-11-28T21:20:00-03:00', id: 1000, fonte: 'Application Error', texto: 'Nome do aplicativo com falha: Discord.exe' }
    ])
    const texto = CrashReport.textoEventos(json)
    assert.match(texto, /Application Hang \(1002\)/)
    assert.match(texto, /javaw\.exe/)
    assert.doesNotMatch(texto, /Discord/)
    assert.strictEqual(CrashReport.textoEventos(JSON.stringify({ hora: 'x', id: 1000, fonte: 'Application Error', texto: 'java.exe falhou' })).includes('java.exe'), true)
    assert.strictEqual(CrashReport.textoEventos('[]'), null)
    assert.strictEqual(CrashReport.textoEventos('nada'), null)
    let rodou = false
    assert.strictEqual(await CrashReport.eventosWindows(Date.now(), { plataforma: 'linux', rodar: async () => { rodou = true; return json } }), null)
    assert.strictEqual(rodou, false)
    assert.match(await CrashReport.eventosWindows(Date.now(), { plataforma: 'win32', rodar: async () => json }), /javaw\.exe/)
})

test('relatório anexa os eventos do Windows como arquivo próprio', async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'crash-eventos-'))
    try {
        const startedAt = Date.now() - 1000
        fs.outputFileSync(path.join(dir, 'logs', 'latest.log'), '[21:28:32] [Render thread/INFO]: fim')
        const r = await CrashReport.collect({ gameDir: dir, crashReport: null, startedAt, maxRam: '4G', tmpDir: path.join(dir, 'tmp'), eventos: async () => '[x] Application Hang (1002)\njavaw.exe parou' })
        const arquivo = r.files.find(f => f.name === 'eventos-windows.txt')
        assert.ok(arquivo)
        assert.match(arquivo.content, /Application Hang/)
        const sem = await CrashReport.collect({ gameDir: dir, crashReport: null, startedAt, maxRam: '4G', tmpDir: path.join(dir, 'tmp'), eventos: async () => null })
        assert.strictEqual(sem.files.some(f => f.name === 'eventos-windows.txt'), false)
    } finally {
        fs.rmSync(dir, { recursive: true, force: true })
    }
})

test('dropsFromLog pega só as quedas, sem reinício, whitelist nem saída pelo menu', () => {
    const log = [
        '[23:36:03] [Render thread/WARN]: Client disconnected with reason: You were kicked from lobby: Server is restarting',
        '[23:39:00] [Render thread/WARN]: Client disconnected with reason: You were kicked from lobby: Server closed',
        '[23:40:10] [Render thread/WARN]: Client disconnected with reason: Timed out',
        '[23:41:00] [Render thread/WARN]: Client disconnected with reason: Proxy shutting down.',
        '[23:42:00] [Render thread/WARN]: Client disconnected with reason: Unable to connect to lobby: You are not whitelisted on this server!',
        '[23:47:34] [Render thread/WARN]: Client disconnected with reason: Internal Exception: io.netty.handler.codec.EncoderException: x',
        '[23:50:00] [Render thread/INFO]: [CHAT] Fulano left the game',
        '[23:52:27] [Render thread/INFO]: Stopping!'
    ].join('\r\n')
    assert.deepStrictEqual(CrashReport.dropsFromLog(log), [
        '[23:40:10] Timed out',
        '[23:47:34] Internal Exception: io.netty.handler.codec.EncoderException: x'
    ])
    assert.deepStrictEqual(CrashReport.dropsFromLog(null), [])
})

test('expulsão do servidor não é queda: vira o aviso com o motivo', () => {
    const line = (t, r) => `[${t}] [Render thread/WARN]: Client disconnected with reason: ${r}`
    const kicks = [line('00:30:55', 'O Oblyvium precisa das texturas para jogar.'), line('00:31:01', 'O Oblyvium precisa das texturas para jogar.')].join('\n')
    assert.deepStrictEqual(CrashReport.dropsFromLog(kicks), [])
    assert.strictEqual(CrashReport.kickFromLog(kicks), '[00:31:01] O Oblyvium precisa das texturas para jogar.')
    // A rede caindo, no idioma do jogo do jogador ou como exceção do Java.
    for(const r of ['Tempo esgotado', 'Tiempo de espera agotado', 'Fim da transmissão', 'Conexão perdida', 'Erro no protocolo de rede', 'Desconectado', 'java.net.SocketException: Connection reset']){
        assert.deepStrictEqual(CrashReport.dropsFromLog(line('01:00:00', r)), [`[01:00:00] ${r}`], r)
        assert.strictEqual(CrashReport.kickFromLog(line('01:00:00', r)), null, r)
    }
    assert.strictEqual(CrashReport.kickFromLog(line('02:00:00', 'Server closed')), null)
    assert.strictEqual(CrashReport.kickFromLog(null), null)
})

test('dropFile começa com Description para o site usar como título', () => {
    assert.strictEqual(CrashReport.dropFile(['[23:40:10] Timed out']), 'Description: Queda do servidor\n[23:40:10] Timed out\n')
})

test('sessionDrops ignora latest.log de antes da partida', async () => {
    const dir = await fs.mkdtemp(path.join(os.tmpdir(), 'queda-'))
    await fs.outputFile(path.join(dir, 'logs', 'latest.log'), '[10:00:00] [Render thread/WARN]: Client disconnected with reason: Timed out\n')
    assert.deepStrictEqual(await CrashReport.sessionDrops(dir, Date.now() - 60_000), { drops: ['[10:00:00] Timed out'], kick: null })
    assert.deepStrictEqual(await CrashReport.sessionDrops(dir, Date.now() + 60_000), { drops: [], kick: null })
    await fs.remove(dir)
})

test('networkCheck junta DNS, TCP, ping de status e site no conexao.txt', async () => {
    const tries = [{ ok: true, ms: 40 }, { ok: false, error: 'ECONNRESET' }, { ok: true, ms: 55 }, { ok: true, ms: 61 }]
    const out = await CrashReport.networkCheck({
        host: 'play.exemplo', port: 25565,
        srv: async () => [{ name: 'b.exemplo', port: 25599, priority: 5 }, { name: 'a.exemplo', port: 25572, priority: 0 }],
        lookup: async (h) => { assert.strictEqual(h, 'a.exemplo'); return [{ address: '203.0.113.7' }] },
        connect: async () => tries.shift(),
        status: async () => ({ players: { online: 12 }, version: { name: 'Velocity 1.21' } }),
        site: async () => { throw Object.assign(new Error('x'), { code: 'ENOTFOUND' }) },
    })
    assert.match(out, /^Teste de rede em .* até play\.exemplo:25565 \(SRV: a\.exemplo:25572\)\n/)
    assert.match(out, /DNS: 203\.0\.113\.7 \(\d+ ms\)/)
    assert.match(out, /TCP no proxy: 3\/4 conectaram, 40 \/ 55 \/ 61 ms\n {2}falha: ECONNRESET/)
    assert.match(out, /Ping de status do Minecraft: \d+ ms, 12 online, versão Velocity 1\.21/)
    assert.match(out, /Site \(api\.oblyvium\.com\.br\): falhou \(ENOTFOUND\)/)
})

test('tcpConnect mede uma conexão real e relata a recusada', async () => {
    const server = require('net').createServer((s) => s.destroy())
    await new Promise((r) => server.listen(0, '127.0.0.1', r))
    const { port } = server.address()
    const ok = await CrashReport.tcpConnect('127.0.0.1', port)
    server.close()
    assert.strictEqual(ok.ok, true)
    const refused = await CrashReport.tcpConnect('127.0.0.1', port)
    assert.deepStrictEqual(refused, { ok: false, error: 'ECONNREFUSED' })
})

test('atualização que reabriu logo some; a que não reabriu vira relatório', async () => {
    const dir = await fs.mkdtemp(path.join(os.tmpdir(), 'upd-'))
    try {
        const marker = path.join(dir, 'atualizacao-pendente.json')
        await fs.writeJson(marker, { de: '5.0.0', para: '5.1.0', em: 1000 })
        assert.strictEqual(await CrashReport.pendingUpdateFailure(dir, '5.1.0', 1000 + 60000), null)
        assert.strictEqual(await fs.pathExists(marker), false)

        await fs.writeJson(marker, { de: '5.0.0', para: '5.1.0', em: 1000 })
        assert.deepStrictEqual(await CrashReport.pendingUpdateFailure(dir, '5.0.0', 2000), { de: '5.0.0', para: '5.1.0', em: 1000, atual: '5.0.0' })
        const late = await CrashReport.pendingUpdateFailure(dir, '5.1.0', 1000 + 3600000)
        assert.strictEqual(late.atual, '5.1.0')

        await fs.outputFile(path.join(dir, 'atualizacao.log'), '[x] [INFO] Jogador clicou em atualizar\n')
        const r = await CrashReport.updateFailureReport(dir, late)
        assert.deepStrictEqual(r.files.map(f => f.name), ['atualizacao.txt', 'atualizacao.log'])
        assert.match(r.files[0].content, /^Description: Falha na atualização do launcher\n/)

        await CrashReport.clearUpdateFailure(dir)
        assert.strictEqual(await CrashReport.pendingUpdateFailure(dir, '5.1.0', 1000), null)
    } finally {
        await fs.remove(dir)
    }
})
