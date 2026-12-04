const AdmZip = require('adm-zip')
const fs = require('fs-extra')
const got = require('got')
const path = require('path')

const Baixador = require('./core/baixador')
const Instancias = require('./instancias')
const Modrinth = require('./modrinth')

const ALLOWED_HOSTS = ['cdn.modrinth.com', 'github.com', 'raw.githubusercontent.com', 'gitlab.com']
const LOADER_DEPS = { 'fabric-loader': 'fabric', forge: 'forge' }
const UNSUPPORTED_DEPS = { neoforge: 'NeoForge', 'quilt-loader': 'Quilt' }
const EXPORT_DIRS = ['mods', 'resourcepacks', 'shaderpacks', 'config', 'defaultconfigs', 'kubejs', 'scripts']
const CONTENT_DIRS = ['mods', 'resourcepacks', 'shaderpacks']

class MrpackError extends Error {
    constructor(code, message, data = {}){
        super(message)
        this.code = code
        this.data = data
    }
}
exports.MrpackError = MrpackError

function safeJoin(root, rel){
    const clean = String(rel).replace(/\\/g, '/')
    if(!clean || clean.startsWith('/') || /^[a-zA-Z]:/.test(clean) || clean.split('/').some(p => p === '..' || p === '')){
        throw new MrpackError('BAD_PATH', `Caminho inválido no modpack: ${rel}`)
    }
    const out = path.resolve(root, ...clean.split('/'))
    if(!out.startsWith(path.resolve(root) + path.sep)){
        throw new MrpackError('BAD_PATH', `Caminho inválido no modpack: ${rel}`)
    }
    return out
}

function readIndex(zip){
    const entry = zip.getEntry('modrinth.index.json')
    if(entry == null){
        throw new MrpackError('NOT_MRPACK', 'O arquivo não é um modpack do Modrinth (.mrpack).')
    }
    const index = JSON.parse(entry.getData().toString('utf8'))
    if(index.game !== 'minecraft' || !index.dependencies?.minecraft){
        throw new MrpackError('NOT_MRPACK', 'O arquivo não é um modpack do Modrinth (.mrpack).')
    }
    return index
}

exports.describe = function(file){
    const index = readIndex(new AdmZip(file))
    return describeIndex(index)
}

function describeIndex(index){
    const deps = index.dependencies
    const unsupported = Object.keys(UNSUPPORTED_DEPS).find(k => deps[k])
    if(unsupported){
        throw new MrpackError('UNSUPPORTED_LOADER', `Modpack de ${UNSUPPORTED_DEPS[unsupported]}`, { loader: UNSUPPORTED_DEPS[unsupported] })
    }
    const key = Object.keys(LOADER_DEPS).find(k => deps[k])
    return {
        name: index.name ?? 'Modpack',
        versionId: index.versionId ?? null,
        mcVersion: deps.minecraft,
        loader: key ? LOADER_DEPS[key] : 'vanilla',
        loaderVersion: key ? deps[key] : null,
        files: (index.files ?? []).length
    }
}

exports.importFile = async function(dataDir, file, { signal, onStatus = () => {}, onProgress = () => {}, name, source = null, iconBuffer = null, iconExt = '.png' } = {}){
    const zip = new AdmZip(file)
    const index = readIndex(zip)
    const info = describeIndex(index)
    const inst = await Instancias.create(dataDir, {
        name: (name ?? info.name).slice(0, 40),
        mcVersion: info.mcVersion,
        loader: info.loader,
        loaderVersion: info.loaderVersion,
        source: source ?? { kind: 'mrpack', name: info.name, versionId: info.versionId }
    })
    const gameDir = Instancias.gameDir(dataDir, inst.id)
    try {
        if(iconBuffer){
            await Instancias.setIconBuffer(dataDir, inst.id, iconBuffer, iconExt).catch(() => {})
        }
        onStatus('Baixando os arquivos do modpack')
        const items = []
        for(const f of index.files ?? []){
            if(f.env?.client === 'unsupported'){
                continue
            }
            const url = (f.downloads ?? []).find(u => {
                try {
                    return ALLOWED_HOSTS.includes(new URL(u).hostname)
                } catch {
                    return false
                }
            })
            if(url == null){
                throw new MrpackError('BAD_URL', `Download fora dos sites permitidos: ${f.path}`)
            }
            items.push({ url, path: safeJoin(gameDir, f.path), sha1: f.hashes?.sha1, size: f.fileSize })
        }
        await Baixador.downloadAll(items, { signal, onProgress })
        onStatus('Copiando as configurações do modpack')
        for(const prefix of ['overrides/', 'client-overrides/']){
            for(const entry of zip.getEntries()){
                if(entry.isDirectory || !entry.entryName.startsWith(prefix)){
                    continue
                }
                const dest = safeJoin(gameDir, entry.entryName.slice(prefix.length))
                await fs.outputFile(dest, entry.getData())
            }
        }
        return await Instancias.get(dataDir, inst.id)
    } catch(err){
        await fs.remove(Instancias.dir(dataDir, inst.id)).catch(() => {})
        throw err
    }
}

async function listFiles(root, rel = ''){
    const dir = path.join(root, rel)
    let names = []
    try {
        names = await fs.readdir(dir)
    } catch {
        return []
    }
    const out = []
    for(const n of names){
        const r = rel ? `${rel}/${n}` : n
        const st = await fs.stat(path.join(root, r))
        if(st.isDirectory()){
            out.push(...await listFiles(root, r))
        } else {
            out.push(r)
        }
    }
    return out
}

exports.exportFile = async function(dataDir, id, dest, { versionId = '1.0.0', summary = '' } = {}){
    const inst = await Instancias.get(dataDir, id)
    if(inst == null){
        throw new MrpackError('NOT_FOUND', 'Modpack não encontrado.')
    }
    const gameDir = Instancias.gameDir(dataDir, id)
    const all = []
    for(const d of EXPORT_DIRS){
        all.push(...(await listFiles(gameDir, d)).filter(r => !r.endsWith('.disabled') && !r.endsWith('.part')))
    }
    const content = all.filter(r => CONTENT_DIRS.includes(r.split('/')[0]) && r.split('/').length === 2)
    let known = new Map()
    try {
        known = await Modrinth.identifyFiles(content.map(r => path.join(gameDir, r)))
    } catch {
        known = new Map()
    }
    const files = []
    const zip = new AdmZip()
    for(const r of all){
        const abs = path.join(gameDir, r)
        const ver = known.get(abs)
        const file = ver?.files?.find(f => f.filename === path.basename(r)) ?? null
        if(file){
            files.push({
                path: r,
                hashes: { sha1: file.hashes.sha1, sha512: file.hashes.sha512 },
                env: { client: 'required', server: r.startsWith('mods/') ? 'required' : 'unsupported' },
                downloads: [file.url],
                fileSize: file.size
            })
        } else {
            zip.addFile(`overrides/${r}`, await fs.readFile(abs))
        }
    }
    const dependencies = { minecraft: inst.mcVersion }
    if(inst.loader === 'fabric'){
        dependencies['fabric-loader'] = inst.loaderVersion
    } else if(inst.loader === 'forge'){
        dependencies.forge = inst.loaderVersion
    }
    const index = { formatVersion: 1, game: 'minecraft', versionId, name: inst.name, summary, files, dependencies }
    zip.addFile('modrinth.index.json', Buffer.from(JSON.stringify(index, null, 2)))
    await fs.ensureDir(path.dirname(dest))
    zip.writeZip(dest)
    return { files: files.length, overrides: all.length - files.length }
}

const http = got.extend({ prefixUrl: 'https://api.modrinth.com/v2', headers: { 'user-agent': 'OblyviumRP/OblyviumLauncher' }, responseType: 'json', timeout: 15000, retry: 1 })

exports.modpackVersion = async function(projectId){
    const versions = await http.get(`project/${encodeURIComponent(projectId)}/version`).json()
    const ok = versions.filter(v => v.loaders.some(l => l === 'fabric' || l === 'forge' || l === 'minecraft'))
    return ok.find(v => v.version_type === 'release') ?? ok[0] ?? null
}

exports.installFromModrinth = async function(dataDir, projectId, { signal, onStatus = () => {}, onProgress = () => {} } = {}){
    const project = await Modrinth.getProject(projectId)
    if(project.project_type !== 'modpack'){
        throw new MrpackError('NOT_MODPACK', 'Esse projeto não é um modpack.')
    }
    const ver = await exports.modpackVersion(project.id)
    if(ver == null){
        throw new MrpackError('UNSUPPORTED_LOADER', 'Modpack sem versão para Fabric, Forge ou vanilla.', { loader: 'NeoForge/Quilt' })
    }
    const file = ver.files.find(f => f.primary) ?? ver.files[0]
    const tmp = path.join(Instancias.root(dataDir), '.baixando', `${ver.id}.mrpack`)
    onStatus(`Baixando ${project.title}`)
    await Modrinth.downloadChecked(file.url, tmp, 'sha512', file.hashes.sha512, file.filename)
    let iconBuffer = null
    let iconExt = '.png'
    if(project.icon_url){
        try {
            iconBuffer = await got(project.icon_url, { timeout: 15000 }).buffer()
            const ext = path.extname(new URL(project.icon_url).pathname).toLowerCase()
            iconExt = Instancias.ICON_EXT.includes(ext) ? ext : '.png'
        } catch {
            iconBuffer = null
        }
    }
    try {
        return await exports.importFile(dataDir, tmp, {
            signal,
            onStatus,
            onProgress,
            name: project.title,
            source: { kind: 'modrinth', projectId: project.id, versionId: ver.id, name: project.title, version: ver.version_number },
            iconBuffer,
            iconExt
        })
    } finally {
        await fs.remove(tmp).catch(() => {})
    }
}
