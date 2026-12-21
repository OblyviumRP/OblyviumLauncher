// Gera o esperado do teste dourado dos modpacks rodando a 5.x (core/metamodrinth.js e core/instalador.js).
// Uso, da raiz do repositório: node crates/launcher-core/tests/golden/gerar-instancias.cjs
// Cada casos-instancias/<nome>.json vira esperado-instancias/<nome>.json. Só roda no Windows.
// Sem rede: o got responde com os arquivos de meta/, o Baixador grava arquivos falsos e o spawn só anota a chamada.
'use strict'
const fs = require('fs')
const os = require('os')
const path = require('path')
const Module = require('module')
const child_process = require('child_process')
const { EventEmitter } = require('events')

const AQUI = __dirname
const REPO = process.env.GOLDEN_REPO || path.resolve(AQUI, '..', '..', '..', '..')
const CORE = path.join(REPO, 'app', 'assets', 'js', 'core')
const AdmZip = require(path.join(REPO, 'node_modules', 'adm-zip'))
const META = 'https://launcher-meta.modrinth.com'

if(process.platform !== 'win32'){
    console.error('Rode no Windows: os caminhos esperados são do Windows.')
    process.exit(1)
}

// O caso que está rodando; os módulos falsos leem e anotam aqui.
let atual = null

const gotFalso = {
    extend: () => ({
        get: (url) => ({
            json: async () => {
                if(!url.startsWith(META + '/')){
                    throw new Error(`fora da meta: ${url}`)
                }
                const nome = url.slice(META.length + 1).split('/').join('_')
                return JSON.parse(fs.readFileSync(path.join(AQUI, 'meta', nome), 'utf8'))
            }
        })
    })
}
const carregar = Module._load
Module._load = function(pedido, ...resto){
    return pedido === 'got' ? gotFalso : carregar.call(this, pedido, ...resto)
}

// O jar falso: o Rust (instances/golden.rs) grava o mesmo, entrada por entrada.
function jarFalso(destino){
    const stem = path.basename(destino, '.jar')
    const zip = new AdmZip()
    zip.addFile('META-INF/MANIFEST.MF', Buffer.from(`Manifest-Version: 1.0\r\nMain-Class: falso.${stem}\r\n`))
    zip.addFile(`META-INF/${stem}.dll`, Buffer.from('x'))
    zip.addFile(`${stem}.dll`, Buffer.from('d'))
    zip.addFile(`linux/${stem}.so`, Buffer.from('s'))
    zip.addFile('pasta/', Buffer.alloc(0))
    zip.addFile(`${stem}.dll.sha1`, Buffer.from('h'))
    zip.addFile(`${stem}.txt`, Buffer.from('t'))
    fs.mkdirSync(path.dirname(destino), { recursive: true })
    zip.writeZip(destino)
}

function arquivoFalso(destino){
    if(destino.endsWith('.jar')){
        return jarFalso(destino)
    }
    fs.mkdirSync(path.dirname(destino), { recursive: true })
    fs.writeFileSync(destino, 'x')
}

const baixadorFalso = {
    downloadAll: async (itens) => {
        // A primeira chamada é o índice de assets: grava o do caso.
        if(atual.indicePendente){
            atual.indicePendente = false
            fs.mkdirSync(path.dirname(itens[0].path), { recursive: true })
            fs.writeFileSync(itens[0].path, JSON.stringify(atual.caso.indice))
            return []
        }
        atual.itens = itens
        for(const it of itens){
            arquivoFalso(it.path)
        }
        return []
    },
    checkSignal: () => {},
    Cancelado: class extends Error {}
}
require.cache[require.resolve(path.join(CORE, 'baixador.js'))] = { exports: baixadorFalso, loaded: true }

child_process.spawn = (program, args, opts) => {
    atual.processos.push({ program, args: args.map(String), cwd: opts.cwd })
    const filho = new EventEmitter()
    filho.stdout = new EventEmitter()
    filho.stderr = new EventEmitter()
    filho.kill = () => {}
    setImmediate(() => filho.emit('close', 0))
    return filho
}

const Meta = require(path.join(CORE, 'metamodrinth.js'))
const Instalador = require(path.join(CORE, 'instalador.js'))

function listar(dir, base = dir){
    if(!fs.existsSync(dir)) return []
    return fs.readdirSync(dir, { withFileTypes: true }).flatMap(e => {
        const p = path.join(dir, e.name)
        return e.isDirectory() ? [path.relative(base, p) + '\\', ...listar(p, base)] : [path.relative(base, p)]
    }).sort()
}

async function rodar(nome){
    const caso = JSON.parse(fs.readFileSync(path.join(AQUI, 'casos-instancias', nome), 'utf8'))
    const tmp = fs.mkdtempSync(path.join(fs.realpathSync(os.homedir()), 'AppData', 'Local', 'Temp', 'golden-inst-'))
    try {
        const commonDir = path.join(tmp, 'dados', 'common')
        const gameDir = path.join(tmp, 'dados', 'instancias', 'inst-00000000', 'jogo')
        fs.mkdirSync(gameDir, { recursive: true })
        const javaExec = path.join(tmp, 'java', 'bin', 'javaw.exe')
        const nativesDir = path.join(tmp, 'WCNatives', '0'.repeat(32))
        atual = { caso, indicePendente: true, itens: [], processos: [], status: [] }
        const inst = caso.instancia
        const version = await Meta.resolve(commonDir, inst)
        const { index } = await Instalador.install({ commonDir, gameDir, version, javaExec, onStatus: s => atual.status.push(s) })
        const args = Instalador.buildArgs({
            commonDir, gameDir, version, index, nativesDir,
            account: caso.conta,
            ramMb: inst.ramMb,
            jvmArgs: inst.jvmArgs,
            width: inst.width,
            height: inst.height,
            fullscreen: inst.fullscreen,
            launcherVersion: caso.launcherVersion,
            clientToken: caso.clientToken
        })
        const trocar = (s) => String(s).split(tmp).join('<RAIZ>')
        const legado = index.map_to_resources
            ? path.join(gameDir, 'resources')
            : index.virtual ? path.join(commonDir, 'assets', 'virtual', version.assetIndex.id) : null
        const saida = {
            // As regras com `os.version` conferem contra esta versão do sistema.
            osRelease: os.release(),
            versao: version,
            arquivos: atual.itens.map(it => ({ url: it.url, path: trocar(it.path), sha1: it.sha1 ?? null, size: it.size ?? null })),
            status: atual.status,
            processadores: atual.processos.map(p => ({ program: trocar(p.program), args: p.args.map(trocar), cwd: trocar(p.cwd) })),
            legado: legado ? listar(legado) : [],
            args: args.map(trocar),
            nativos: listar(nativesDir)
        }
        fs.mkdirSync(path.join(AQUI, 'esperado-instancias'), { recursive: true })
        fs.writeFileSync(path.join(AQUI, 'esperado-instancias', nome), JSON.stringify(saida, null, 1) + '\n')
        console.log(`${nome}: ${saida.arquivos.length} arquivos, ${saida.processadores.length} processadores, ${saida.args.length} argumentos, ${saida.nativos.length} nativos`)
    } finally {
        fs.rmSync(tmp, { recursive: true, force: true })
    }
}

;(async () => {
    for(const nome of fs.readdirSync(path.join(AQUI, 'casos-instancias')).filter(n => n.endsWith('.json')).sort()){
        await rodar(nome)
    }
})().catch(err => { console.error(err); process.exit(1) })
