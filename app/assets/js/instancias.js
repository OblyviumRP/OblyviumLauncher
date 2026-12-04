const crypto = require('crypto')
const fs = require('fs-extra')
const path = require('path')

const ID_PATTERN = /^inst-[0-9a-f]{8}$/
const LOADERS = ['vanilla', 'fabric', 'forge']
const ICON_EXT = ['.png', '.jpg', '.jpeg', '.webp', '.gif']
const ICON_MAX = 5 * 1024 * 1024
const META = 'instancia.json'
const EDITABLE = ['name', 'mcVersion', 'loader', 'loaderVersion', 'ramMb', 'jvmArgs', 'javaPath', 'width', 'height', 'fullscreen', 'lastPlayed', 'playTimeMs', 'source']

exports.LOADERS = LOADERS
exports.ICON_EXT = ICON_EXT

exports.isId = function(id){
    return typeof id === 'string' && ID_PATTERN.test(id)
}

exports.root = function(dataDir){
    return path.join(dataDir, 'instancias')
}

exports.dir = function(dataDir, id){
    if(!exports.isId(id)){
        throw new Error(`Instância inválida: ${id}`)
    }
    return path.join(exports.root(dataDir), id)
}

exports.gameDir = function(dataDir, id){
    return path.join(exports.dir(dataDir, id), 'jogo')
}

exports.iconPath = function(dataDir, inst){
    return inst?.icon ? path.join(exports.dir(dataDir, inst.id), inst.icon) : null
}

exports.validateName = function(name){
    const trimmed = String(name ?? '').trim()
    return trimmed.length >= 1 && trimmed.length <= 40 ? trimmed : null
}

function normalize(raw, id){
    if(raw == null || typeof raw !== 'object'){
        return null
    }
    const loader = LOADERS.includes(raw.loader) ? raw.loader : 'vanilla'
    return {
        id,
        name: exports.validateName(raw.name) ?? 'Modpack',
        icon: typeof raw.icon === 'string' && ICON_EXT.includes(path.extname(raw.icon).toLowerCase()) && path.basename(raw.icon) === raw.icon ? raw.icon : null,
        mcVersion: String(raw.mcVersion ?? ''),
        loader,
        loaderVersion: loader === 'vanilla' ? null : (raw.loaderVersion ? String(raw.loaderVersion) : null),
        created: raw.created ?? new Date().toISOString(),
        lastPlayed: raw.lastPlayed ?? null,
        playTimeMs: Number(raw.playTimeMs) > 0 ? Number(raw.playTimeMs) : 0,
        ramMb: Number(raw.ramMb) > 0 ? Math.round(Number(raw.ramMb)) : null,
        jvmArgs: typeof raw.jvmArgs === 'string' ? raw.jvmArgs : '',
        javaPath: typeof raw.javaPath === 'string' && raw.javaPath ? raw.javaPath : null,
        width: Number(raw.width) > 0 ? Math.round(Number(raw.width)) : null,
        height: Number(raw.height) > 0 ? Math.round(Number(raw.height)) : null,
        fullscreen: raw.fullscreen === true,
        source: raw.source && typeof raw.source === 'object' ? raw.source : null
    }
}

async function writeMeta(dataDir, inst){
    const file = path.join(exports.dir(dataDir, inst.id), META)
    await fs.ensureDir(path.dirname(file))
    await fs.writeJson(`${file}.tmp`, inst, { spaces: 2 })
    await fs.move(`${file}.tmp`, file, { overwrite: true })
}

exports.get = async function(dataDir, id){
    if(!exports.isId(id)){
        return null
    }
    try {
        return normalize(await fs.readJson(path.join(exports.dir(dataDir, id), META)), id)
    } catch {
        return null
    }
}

exports.list = async function(dataDir){
    let names = []
    try {
        names = await fs.readdir(exports.root(dataDir))
    } catch {
        return []
    }
    const out = []
    for(const name of names.filter(exports.isId)){
        const inst = await exports.get(dataDir, name)
        if(inst != null){
            out.push(inst)
        }
    }
    return out.sort((a, b) => String(b.lastPlayed ?? b.created).localeCompare(String(a.lastPlayed ?? a.created)))
}

exports.newId = function(){
    return `inst-${crypto.randomBytes(4).toString('hex')}`
}

exports.create = async function(dataDir, { name, mcVersion, loader, loaderVersion = null, source = null }){
    const valid = exports.validateName(name)
    if(valid == null){
        throw new Error('Nome inválido')
    }
    if(!mcVersion){
        throw new Error('Versão inválida')
    }
    let id = exports.newId()
    while(await fs.pathExists(exports.dir(dataDir, id))){
        id = exports.newId()
    }
    const inst = normalize({ name: valid, mcVersion, loader, loaderVersion, source, created: new Date().toISOString() }, id)
    await fs.ensureDir(exports.gameDir(dataDir, id))
    await writeMeta(dataDir, inst)
    return inst
}

exports.update = async function(dataDir, id, patch){
    const inst = await exports.get(dataDir, id)
    if(inst == null){
        throw new Error(`Instância não encontrada: ${id}`)
    }
    const next = { ...inst }
    for(const key of EDITABLE){
        if(patch[key] !== undefined){
            next[key] = patch[key]
        }
    }
    if(patch.name !== undefined && exports.validateName(patch.name) == null){
        throw new Error('Nome inválido')
    }
    const out = normalize(next, id)
    await writeMeta(dataDir, out)
    return out
}

exports.setIcon = async function(dataDir, id, srcFile){
    const inst = await exports.get(dataDir, id)
    if(inst == null){
        throw new Error(`Instância não encontrada: ${id}`)
    }
    const ext = path.extname(srcFile).toLowerCase()
    if(!ICON_EXT.includes(ext)){
        throw Object.assign(new Error('Formato de imagem não aceito'), { code: 'ICON_FORMAT' })
    }
    const st = await fs.stat(srcFile)
    if(st.size > ICON_MAX){
        throw Object.assign(new Error('Imagem grande demais'), { code: 'ICON_SIZE' })
    }
    const name = `icone-${Date.now()}${ext}`
    await fs.copy(srcFile, path.join(exports.dir(dataDir, id), name))
    if(inst.icon){
        await fs.remove(path.join(exports.dir(dataDir, id), inst.icon)).catch(() => {})
    }
    inst.icon = name
    await writeMeta(dataDir, inst)
    return inst
}

exports.setIconBuffer = async function(dataDir, id, buf, ext){
    const tmp = path.join(exports.dir(dataDir, id), `.icone-tmp${ext}`)
    await fs.writeFile(tmp, buf)
    try {
        return await exports.setIcon(dataDir, id, tmp)
    } finally {
        await fs.remove(tmp).catch(() => {})
    }
}

exports.clearIcon = async function(dataDir, id){
    const inst = await exports.get(dataDir, id)
    if(inst?.icon){
        await fs.remove(path.join(exports.dir(dataDir, id), inst.icon)).catch(() => {})
        inst.icon = null
        await writeMeta(dataDir, inst)
    }
    return inst
}

exports.duplicate = async function(dataDir, id){
    const src = await exports.get(dataDir, id)
    if(src == null){
        throw new Error(`Instância não encontrada: ${id}`)
    }
    const copy = await exports.create(dataDir, { name: `${src.name} (cópia)`.slice(0, 40), mcVersion: src.mcVersion, loader: src.loader, loaderVersion: src.loaderVersion, source: src.source })
    await fs.copy(exports.gameDir(dataDir, id), exports.gameDir(dataDir, copy.id), {
        overwrite: true,
        filter: p => !['logs', 'crash-reports'].includes(path.relative(exports.gameDir(dataDir, id), p).split(path.sep)[0])
    })
    if(src.icon){
        await fs.copy(path.join(exports.dir(dataDir, id), src.icon), path.join(exports.dir(dataDir, copy.id), src.icon))
    }
    return exports.update(dataDir, copy.id, { ramMb: src.ramMb, jvmArgs: src.jvmArgs, javaPath: src.javaPath, width: src.width, height: src.height, fullscreen: src.fullscreen }).then(async inst => {
        if(src.icon){
            const meta = { ...inst, icon: src.icon }
            await writeMeta(dataDir, meta)
            return meta
        }
        return inst
    })
}
