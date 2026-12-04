const AdmZip = require('adm-zip')
const fs = require('fs-extra')
const path = require('path')

const Baixador = require('./core/baixador')
const Modrinth = require('./modrinth')

const INDEX = 'oblyvium-adicoes.json'
const EMBED = 'arquivos/'
const EXTENSION = '.oblyvium'
const ALLOWED_HOSTS = ['cdn.modrinth.com']
const OPTION_FILES = ['options.txt', 'optionsof.txt', 'optionsshaders.txt']
const LINKABLE = ['mods', 'resourcepacks', 'shaderpacks']

exports.EXTENSION = EXTENSION

class AdicoesError extends Error {
    constructor(code, message){
        super(message)
        this.code = code
    }
}
exports.AdicoesError = AdicoesError

function safeJoin(root, rel){
    const clean = String(rel).replace(/\\/g, '/')
    if(!clean || clean.startsWith('/') || /^[a-zA-Z]:/.test(clean) || clean.split('/').some(p => p === '..' || p === '' || p === '.')){
        throw new AdicoesError('BAD_PATH', `Caminho inválido: ${rel}`)
    }
    const out = path.resolve(root, ...clean.split('/'))
    if(!out.startsWith(path.resolve(root) + path.sep)){
        throw new AdicoesError('BAD_PATH', `Caminho inválido: ${rel}`)
    }
    return out
}

async function walk(root, rel){
    const dir = path.join(root, rel)
    let names = []
    try {
        names = await fs.readdir(dir)
    } catch {
        return []
    }
    const out = []
    for(const n of names){
        const r = `${rel}/${n}`
        const st = await fs.stat(path.join(root, r))
        if(st.isDirectory()){
            out.push(...await walk(root, r))
        } else if(!n.endsWith('.part')){
            out.push(r)
        }
    }
    return out
}

function categoryOf(rel){
    const top = rel.split('/')[0]
    if(top === 'mods'){
        return 'mods'
    }
    if(top === 'resourcepacks'){
        return 'resourcepacks'
    }
    if(top === 'shaderpacks'){
        return 'shaders'
    }
    if(top === 'config'){
        return 'configs'
    }
    return 'options'
}

exports.collect = async function(gameDir, include){
    const files = []
    if(include.mods){
        files.push(...(await walk(gameDir, 'mods')).filter(r => r.split('/').length === 2 && r.toLowerCase().endsWith('.jar')))
    }
    if(include.resourcepacks){
        files.push(...await walk(gameDir, 'resourcepacks'))
    }
    if(include.shaders){
        files.push(...(await walk(gameDir, 'shaderpacks')).filter(r => !r.endsWith('.txt')))
    }
    if(include.configs){
        files.push(...await walk(gameDir, 'config'))
    }
    if(include.options){
        for(const f of OPTION_FILES){
            if(await fs.pathExists(path.join(gameDir, f))){
                files.push(f)
            }
        }
    }
    return files
}

exports.summarize = function(entries){
    const counts = { mods: 0, resourcepacks: 0, shaders: 0, configs: 0, options: 0 }
    for(const e of entries){
        counts[categoryOf(e.path)]++
    }
    return counts
}

exports.exportFile = async function(gameDir, server, dest, include){
    const rels = await exports.collect(gameDir, include)
    if(rels.length === 0){
        throw new AdicoesError('EMPTY', 'Nada para compartilhar com essas opções.')
    }
    const linkable = rels.filter(r => LINKABLE.includes(r.split('/')[0]) && r.split('/').length === 2)
    let known = new Map()
    try {
        known = await Modrinth.identifyFiles(linkable.map(r => path.join(gameDir, r)))
    } catch {
        known = new Map()
    }
    const zip = new AdmZip()
    const files = []
    for(const r of rels){
        const abs = path.join(gameDir, r)
        const ver = known.get(abs)
        const file = ver?.files?.find(f => f.filename === path.basename(r.replace(/\.disabled$/, ''))) ?? null
        if(file && !r.endsWith('.disabled')){
            files.push({ path: r, url: file.url, sha1: file.hashes.sha1, size: file.size })
        } else {
            zip.addFile(EMBED + r, await fs.readFile(abs))
            files.push({ path: r })
        }
    }
    const index = {
        formato: 1,
        servidor: { id: server.id, nome: server.name, minecraft: server.mcVersion },
        criado: new Date().toISOString(),
        files
    }
    zip.addFile(INDEX, Buffer.from(JSON.stringify(index, null, 2)))
    await fs.ensureDir(path.dirname(dest))
    zip.writeZip(dest)
    return exports.summarize(files)
}

function readIndex(zip){
    const entry = zip.getEntry(INDEX)
    if(entry == null){
        throw new AdicoesError('NOT_ADDITIONS', 'O arquivo não é um pacote de adições do Oblyvium.')
    }
    const index = JSON.parse(entry.getData().toString('utf8'))
    if(index.formato !== 1 || !index.servidor?.id || !Array.isArray(index.files)){
        throw new AdicoesError('NOT_ADDITIONS', 'O arquivo não é um pacote de adições do Oblyvium.')
    }
    return index
}

exports.describe = function(file){
    const index = readIndex(new AdmZip(file))
    return { server: index.servidor, created: index.criado ?? null, counts: exports.summarize(index.files) }
}

exports.importFile = async function(gameDir, file, { signal, onProgress = () => {} } = {}){
    const zip = new AdmZip(file)
    const index = readIndex(zip)
    const downloads = []
    const embedded = []
    for(const f of index.files){
        const dest = safeJoin(gameDir, f.path)
        if(f.url){
            let host = ''
            try {
                host = new URL(f.url).hostname
            } catch {
                host = ''
            }
            if(!ALLOWED_HOSTS.includes(host)){
                throw new AdicoesError('BAD_URL', `Download fora dos sites permitidos: ${f.path}`)
            }
            downloads.push({ url: f.url, path: dest, sha1: f.sha1, size: f.size })
        } else {
            const entry = zip.getEntry(EMBED + f.path)
            if(entry == null){
                throw new AdicoesError('MISSING', `Arquivo faltando no pacote: ${f.path}`)
            }
            embedded.push({ dest, entry })
        }
    }
    await Baixador.downloadAll(downloads, { signal, onProgress })
    for(const { dest, entry } of embedded){
        await fs.outputFile(dest, entry.getData())
    }
    return exports.summarize(index.files)
}
