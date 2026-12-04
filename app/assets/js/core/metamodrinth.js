const fs = require('fs-extra')
const got = require('got')
const path = require('path')

const META = 'https://launcher-meta.modrinth.com'
const PLACEHOLDER = '${modrinth.gameVersion}'
const TTL = 10 * 60_000

const http = got.extend({
    headers: { 'user-agent': 'OblyviumRP/OblyviumLauncher' },
    responseType: 'json',
    timeout: 20000,
    retry: 2
})

const cache = new Map()

function getJson(url){
    const hit = cache.get(url)
    if(hit && hit.until > Date.now()){
        return hit.promise
    }
    const promise = http.get(url).json()
    cache.set(url, { until: Date.now() + TTL, promise })
    promise.catch(() => cache.delete(url))
    return promise
}

exports.minecraftManifest = function(){
    return getJson(`${META}/minecraft/v0/manifest.json`)
}

exports.loaderManifest = function(loader){
    return getJson(`${META}/${loader}/v0/manifest.json`)
}

exports.gameVersions = async function(){
    const m = await exports.minecraftManifest()
    return m.versions.map(v => ({ id: v.id, type: v.type, releaseTime: v.releaseTime }))
}

exports.supportedGameVersions = async function(loader){
    if(loader === 'vanilla'){
        return null
    }
    const m = await exports.loaderManifest(loader)
    return new Set(m.gameVersions.filter(g => g.id !== PLACEHOLDER && (loader === 'fabric' || g.loaders.length > 0)).map(g => g.id))
}

exports.loaderVersions = async function(loader, mcVersion){
    if(loader === 'vanilla'){
        return []
    }
    const m = await exports.loaderManifest(loader)
    const gv = loader === 'fabric' ? m.gameVersions.find(g => g.id === PLACEHOLDER) : m.gameVersions.find(g => g.id === mcVersion)
    return (gv?.loaders ?? []).map(l => ({ id: l.id, stable: Boolean(l.stable), url: l.url }))
}

exports.defaultLoaderVersion = async function(loader, mcVersion){
    const list = await exports.loaderVersions(loader, mcVersion)
    return (list.find(l => l.stable) ?? list[0])?.id ?? null
}

exports.mavenPath = function(coord){
    const [main, ext = 'jar'] = coord.split('@')
    const [g, a, v, c] = main.split(':')
    return [...g.split('.'), a, v, `${a}-${v}${c ? `-${c}` : ''}.${ext}`].join('/')
}

function libKey(name){
    const [g, a, , c] = String(name).split('@')[0].split(':')
    return `${g}:${a}${c ? `:${c}` : ''}`
}

function mergeLibraries(first, second){
    const seen = new Set()
    const out = []
    for(const lib of [...first, ...second]){
        const key = lib.include_in_classpath === false ? `full:${lib.name}` : `${libKey(lib.name)}|${JSON.stringify(lib.rules ?? null)}`
        if(seen.has(key)){
            continue
        }
        seen.add(key)
        out.push(lib)
    }
    return out
}

function merge(base, lj){
    const args = base.arguments || lj.arguments
        ? {
            game: [...(base.arguments?.game ?? []), ...(lj.arguments?.game ?? [])],
            jvm: [...(base.arguments?.jvm ?? []), ...(lj.arguments?.jvm ?? [])]
        }
        : undefined
    return {
        ...base,
        id: lj.id ?? base.id,
        inheritsFrom: base.id,
        mainClass: lj.mainClass ?? base.mainClass,
        libraries: mergeLibraries(lj.libraries ?? [], base.libraries ?? []),
        arguments: args,
        minecraftArguments: lj.minecraftArguments ?? base.minecraftArguments,
        data: lj.data,
        processors: lj.processors
    }
}

exports.resolve = async function(commonDir, { mcVersion, loader, loaderVersion }){
    const cacheFile = path.join(commonDir, 'instancias-meta', `${mcVersion}-${loader}-${loaderVersion ?? 'base'}.json`)
    try {
        const m = await exports.minecraftManifest()
        const entry = m.versions.find(v => v.id === mcVersion)
        if(entry == null){
            throw Object.assign(new Error(`Versão ${mcVersion} não existe`), { code: 'NO_VERSION' })
        }
        const base = await getJson(entry.url)
        let version = base
        if(loader !== 'vanilla'){
            const lv = loaderVersion ?? await exports.defaultLoaderVersion(loader, mcVersion)
            const list = await exports.loaderVersions(loader, mcVersion)
            const found = list.find(l => l.id === lv)
            if(found == null){
                throw Object.assign(new Error(`${loader} ${lv} não existe para ${mcVersion}`), { code: 'NO_LOADER' })
            }
            const raw = JSON.stringify(await getJson(found.url)).split(PLACEHOLDER).join(mcVersion)
            version = merge(base, JSON.parse(raw))
        }
        await fs.outputJson(cacheFile, version).catch(() => {})
        return version
    } catch(err){
        if(err?.code === 'NO_VERSION' || err?.code === 'NO_LOADER'){
            throw err
        }
        if(await fs.pathExists(cacheFile)){
            return fs.readJson(cacheFile)
        }
        throw err
    }
}
