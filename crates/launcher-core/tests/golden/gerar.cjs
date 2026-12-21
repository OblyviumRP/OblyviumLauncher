// Gera os argumentos esperados do teste dourado rodando o ProcessBuilder da 5.x (app/assets/js/processbuilder.js).
// Uso, da raiz do repositório: node crates/launcher-core/tests/golden/gerar.cjs
// Cada casos/<nome>.json vira esperado/<nome>.json. Só roda no Windows (os caminhos esperados são do Windows).
'use strict'
const fs = require('fs')
const os = require('os')
const path = require('path')
const crypto = require('crypto')
const child_process = require('child_process')
const { EventEmitter } = require('events')

const AQUI = __dirname
const REPO = process.env.GOLDEN_REPO || path.resolve(AQUI, '..', '..', '..', '..')
const APP = path.join(REPO, 'app', 'assets', 'js')
const AdmZip = require(path.join(REPO, 'node_modules', 'adm-zip'))
const { HeliosDistribution } = require(path.join(REPO, 'node_modules', 'helios-core', 'dist', 'common', 'distribution', 'DistributionFactory.js'))
const { DistributionIndexProcessor } = require(path.join(REPO, 'node_modules', 'helios-core', 'dist', 'dl', 'distribution', 'DistributionIndexProcessor.js'))

if(process.platform !== 'win32'){
    console.error('Rode no Windows: os caminhos esperados são do Windows.')
    process.exit(1)
}

// O caso que está rodando; os módulos falsos leem daqui.
let atual = null

const configFalsa = {
    getCommonDirectory: () => atual.common,
    getInstanceDirectory: () => atual.instances,
    getTempNativeFolder: () => 'WCNatives',
    getModConfiguration: (key) => (key === atual.configKey ? { id: key, mods: atual.caso.config.mods } : null),
    getMaxRAM: () => atual.caso.config.maxRAM,
    getAutoConnect: () => atual.caso.config.autoConnect,
    getProfileFullscreen: () => atual.caso.config.game.fullscreen,
    getProfileGameWidth: () => atual.caso.config.game.resWidth,
    getProfileGameHeight: () => atual.caso.config.game.resHeight,
    getJavaExecutable: () => path.join(atual.dados, 'runtime', 'x64', 'jdk', 'bin', 'javaw.exe'),
    isManagedJava: () => true
}
const vacFalso = {
    unpackVac: (dir) => {
        if(!atual.caso.vac) return null
        fs.mkdirSync(dir, { recursive: true })
        const vac = { agent: path.join(dir, 'vac-agente.jar'), mod: path.join(dir, 'vac-mod.jar') }
        fs.writeFileSync(vac.agent, 'a')
        fs.writeFileSync(vac.mod, 'm')
        return vac
    }
}
require.cache[require.resolve(path.join(APP, 'configmanager.js'))] = { exports: configFalsa, loaded: true }
require.cache[require.resolve(path.join(APP, 'vac.js'))] = { exports: vacFalso, loaded: true }

// Pasta temporária e nome dos nativos fixos; spawn só guarda o que receberia.
let chamada = null
os.tmpdir = () => atual.tmp
crypto.pseudoRandomBytes = (n) => Buffer.alloc(n)
child_process.spawn = (program, args, opts) => {
    chamada = { program, args: args.map(String), cwd: opts.cwd }
    const filho = new EventEmitter()
    filho.stdout = new EventEmitter(); filho.stdout.setEncoding = () => {}
    filho.stderr = new EventEmitter(); filho.stderr.setEncoding = () => {}
    filho.unref = () => {}
    return filho
}
const ProcessBuilder = require(path.join(APP, 'processbuilder.js'))

function montar(raiz, caso){
    for(const [rel, nome] of Object.entries(caso.manifestos ?? {})){
        const destino = path.join(raiz, rel)
        fs.mkdirSync(path.dirname(destino), { recursive: true })
        fs.copyFileSync(path.join(AQUI, 'manifestos', nome), destino)
    }
    for(const [rel, modelo] of Object.entries(caso.zips ?? {})){
        const destino = path.join(raiz, rel)
        const jar = path.basename(rel, path.extname(rel))
        const zip = new AdmZip()
        for(const [entrada, conteudo] of Object.entries(caso.modelos[modelo])){
            zip.addFile(entrada.replaceAll('{jar}', jar), Buffer.from(conteudo.replaceAll('{jar}', jar), 'utf8'))
        }
        fs.mkdirSync(path.dirname(destino), { recursive: true })
        zip.writeZip(destino)
    }
    for(const [rel, conteudo] of Object.entries(caso.arquivos ?? {})){
        const destino = path.join(raiz, rel)
        fs.mkdirSync(path.dirname(destino), { recursive: true })
        fs.writeFileSync(destino, conteudo)
    }
}

function listar(dir, base = dir){
    if(!fs.existsSync(dir)) return []
    return fs.readdirSync(dir, { withFileTypes: true }).flatMap(e => {
        const p = path.join(dir, e.name)
        return e.isDirectory() ? [path.relative(base, p) + '\\', ...listar(p, base)] : [path.relative(base, p)]
    }).sort()
}

async function rodar(nome){
    const caso = JSON.parse(fs.readFileSync(path.join(AQUI, 'casos', nome), 'utf8'))
    const tmp = fs.mkdtempSync(path.join(fs.realpathSync(os.homedir()), 'AppData', 'Local', 'Temp', 'golden-'))
    try {
        const dados = path.join(tmp, 'dados')
        atual = { caso, tmp, dados, common: path.join(dados, 'common'), instances: path.join(dados, 'instances') }
        montar(dados, caso)
        const distro = new HeliosDistribution({ version: '1.0.0', servers: [caso.servidor] }, atual.common, atual.instances)
        const serv = distro.getServerById(caso.servidor.id)
        const perfil = caso.perfil
        atual.configKey = perfil ? `${serv.rawServer.id}@${perfil}` : serv.rawServer.id
        const gameDir = perfil ? path.join(atual.instances, '.perfis', perfil, serv.rawServer.id) : path.join(atual.instances, serv.rawServer.id)
        const modLoader = await new DistributionIndexProcessor(atual.common, distro, serv.rawServer.id).loadModLoaderVersionJson()
        const vanilla = JSON.parse(fs.readFileSync(path.join(atual.common, 'versions', serv.rawServer.minecraftVersion, `${serv.rawServer.minecraftVersion}.json`), 'utf8'))
        chamada = null
        new ProcessBuilder(serv, vanilla, modLoader, caso.conta, caso.launcherVersion, { gameDir, configKey: atual.configKey }).build()
        const nativos = path.join(tmp, 'WCNatives', '0'.repeat(32))
        // A pasta temporária some do resultado, também escapada dentro dos JSON gravados.
        const trocar = (s) => s.split(tmp).join('<RAIZ>').split(JSON.stringify(tmp).slice(1, -1)).join('<RAIZ>')
        const ler = (p) => (fs.existsSync(p) ? trocar(fs.readFileSync(p, 'utf8')) : null)
        const saida = {
            // O 5.x confere regras com `os.version` contra esta versão do sistema.
            osRelease: os.release(),
            program: trocar(chamada.program),
            cwd: trocar(chamada.cwd),
            args: chamada.args.map(trocar),
            nativos: listar(nativos),
            arquivos: {
                'forgeMods.list': ler(path.join(gameDir, 'forgeMods.list')),
                'forgeModList.json': ler(path.join(gameDir, 'forgeModList.json')),
                'liteloaderModList.json': ler(path.join(gameDir, 'liteloaderModList.json')),
                sentinel: fs.existsSync(path.join(gameDir, 'sentinel'))
            },
            // JSON que o launcher gravou (Forge antigo: version.json tirado do jar).
            json: Object.fromEntries(listar(path.join(atual.common, 'versions'))
                .filter(rel => rel.endsWith('.json') && !Object.keys(caso.manifestos ?? {}).some(m => path.join('common', 'versions', rel) === path.normalize(m)))
                .map(rel => [rel, ler(path.join(atual.common, 'versions', rel))]))
        }
        fs.mkdirSync(path.join(AQUI, 'esperado'), { recursive: true })
        fs.writeFileSync(path.join(AQUI, 'esperado', nome), JSON.stringify(saida, null, 1) + '\n')
        console.log(`${nome}: ${saida.args.length} argumentos, ${saida.nativos.length} nativos`)
    } finally {
        fs.rmSync(tmp, { recursive: true, force: true })
    }
}

;(async () => {
    for(const nome of fs.readdirSync(path.join(AQUI, 'casos')).filter(n => n.endsWith('.json')).sort()){
        await rodar(nome)
    }
})().catch(err => { console.error(err); process.exit(1) })
