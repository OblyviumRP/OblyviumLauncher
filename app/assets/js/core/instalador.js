const AdmZip = require('adm-zip')
const child_process = require('child_process')
const fs = require('fs-extra')
const os = require('os')
const path = require('path')

const Baixador = require('./baixador')
const Meta = require('./metamodrinth')

const LIBRARIES_URL = 'https://libraries.minecraft.net/'
const RESOURCES_URL = 'https://resources.download.minecraft.net'
const SEP = process.platform === 'win32' ? ';' : ':'

function baseOs(){
    return process.platform === 'win32' ? 'windows' : process.platform === 'darwin' ? 'osx' : 'linux'
}

function osName(){
    const arch = process.arch === 'arm64' ? '-arm64' : process.arch === 'arm' ? '-arm32' : ''
    return baseOs() + arch
}

function ruleMatches(rule, features){
    if(rule.os){
        if(rule.os.name && rule.os.name !== osName()){
            return false
        }
        if(rule.os.arch && !(rule.os.arch === 'x86' ? process.arch === 'ia32' : rule.os.arch === process.arch)){
            return false
        }
        if(rule.os.version){
            try {
                if(!new RegExp(rule.os.version).test(os.release())){
                    return false
                }
            } catch {
                return false
            }
        }
    }
    if(rule.features){
        for(const [k, v] of Object.entries(rule.features)){
            if(v != null && Boolean(features[k]) !== Boolean(v)){
                return false
            }
        }
    }
    return true
}

function allowed(rules, features = {}){
    if(!Array.isArray(rules) || rules.length === 0){
        return true
    }
    let ok = false
    for(const rule of rules){
        if(ruleMatches(rule, features)){
            ok = rule.action === 'allow'
        }
    }
    return ok
}
exports.allowed = allowed

function libDir(commonDir){
    return path.join(commonDir, 'libraries')
}

function libraryArtifact(lib){
    const rel = lib.downloads?.artifact?.path ?? Meta.mavenPath(lib.name)
    const url = lib.downloads?.artifact?.url ?? `${lib.url ?? LIBRARIES_URL}${Meta.mavenPath(lib.name)}`
    return { rel, url, sha1: lib.downloads?.artifact?.sha1, size: lib.downloads?.artifact?.size }
}

function nativeArtifact(lib){
    if(!lib.natives){
        return null
    }
    const key = lib.natives[osName()] ?? lib.natives[baseOs()]
    if(key == null){
        return null
    }
    const classifier = key.replace('${arch}', process.arch === 'ia32' ? '32' : '64')
    const art = lib.downloads?.classifiers?.[classifier]
    const [g, a, v] = lib.name.split(':')
    const rel = art?.path ?? Meta.mavenPath(`${g}:${a}:${v}:${classifier}`)
    return { rel, url: art?.url ?? `${lib.url ?? LIBRARIES_URL}${rel}`, sha1: art?.sha1, size: art?.size, exclude: lib.extract?.exclude ?? ['META-INF/'] }
}

function isNewStyleNative(lib){
    const parts = String(lib.name).split(':')
    return parts[1]?.includes('natives') || parts[3]?.startsWith('natives-')
}

exports.clientJar = function(commonDir, version){
    return path.join(commonDir, 'versions', version.id, `${version.id}.jar`)
}

function assetIndexPath(commonDir, version){
    return path.join(commonDir, 'assets', 'indexes', `${version.assetIndex.id}.json`)
}

function legacyAssetsDir(commonDir, version, gameDir, index){
    if(index?.map_to_resources){
        return path.join(gameDir, 'resources')
    }
    if(index?.virtual){
        return path.join(commonDir, 'assets', 'virtual', version.assetIndex.id)
    }
    return null
}

async function collect(commonDir, version){
    const items = []
    const libs = libDir(commonDir)
    for(const lib of version.libraries ?? []){
        if(!allowed(lib.rules) || lib.downloadable === false){
            continue
        }
        const nat = nativeArtifact(lib)
        if(nat){
            items.push({ url: nat.url, path: path.join(libs, nat.rel), sha1: nat.sha1, size: nat.size })
        }
        if(lib.natives && !lib.downloads?.artifact){
            continue
        }
        const art = libraryArtifact(lib)
        items.push({ url: art.url, path: path.join(libs, art.rel), sha1: art.sha1, size: art.size })
    }
    const client = version.downloads?.client
    if(client){
        items.push({ url: client.url, path: exports.clientJar(commonDir, version), sha1: client.sha1, size: client.size })
    }
    const log = version.logging?.client?.file
    if(log){
        items.push({ url: log.url, path: path.join(commonDir, 'assets', 'log_configs', log.id), sha1: log.sha1, size: log.size })
    }
    return items
}

async function loadAssetIndex(commonDir, version, signal){
    const file = assetIndexPath(commonDir, version)
    await Baixador.downloadAll([{ url: version.assetIndex.url, path: file, sha1: version.assetIndex.sha1, size: version.assetIndex.size }], { signal })
    return fs.readJson(file)
}

function assetItems(commonDir, index){
    return Object.values(index.objects ?? {}).map(o => ({
        url: `${RESOURCES_URL}/${o.hash.slice(0, 2)}/${o.hash}`,
        path: path.join(commonDir, 'assets', 'objects', o.hash.slice(0, 2), o.hash),
        sha1: o.hash,
        size: o.size
    }))
}

async function copyLegacyAssets(commonDir, version, gameDir, index){
    const dest = legacyAssetsDir(commonDir, version, gameDir, index)
    if(dest == null){
        return
    }
    for(const [name, o] of Object.entries(index.objects ?? {})){
        const target = path.join(dest, ...name.split('/'))
        if(!await fs.pathExists(target)){
            await fs.copy(path.join(commonDir, 'assets', 'objects', o.hash.slice(0, 2), o.hash), target)
        }
    }
}

function mainClassOf(jar){
    const entry = new AdmZip(jar).getEntry('META-INF/MANIFEST.MF')
    const text = entry ? entry.getData().toString('utf8') : ''
    const m = /^Main-Class:\s*(.+)$/m.exec(text)
    if(!m){
        throw new Error(`Sem Main-Class em ${path.basename(jar)}`)
    }
    return m[1].trim()
}

async function runProcessors(commonDir, version, javaExec, { signal, onStatus }){
    if(!Array.isArray(version.processors) || version.processors.length === 0){
        return
    }
    const marker = path.join(commonDir, 'versions', version.id, '.processado')
    if(await fs.pathExists(marker)){
        return
    }
    const libs = libDir(commonDir)
    const lib = coord => path.join(libs, ...Meta.mavenPath(coord).split('/'))
    const value = v => {
        const s = String(v)
        if(/^\[.+\]$/.test(s)){
            return lib(s.slice(1, -1))
        }
        if(/^'.*'$/.test(s)){
            return s.slice(1, -1)
        }
        return s
    }
    const data = {
        SIDE: 'client',
        MINECRAFT_JAR: exports.clientJar(commonDir, version),
        MINECRAFT_VERSION: version.inheritsFrom ?? version.id,
        ROOT: commonDir,
        LIBRARY_DIR: libs
    }
    for(const [k, v] of Object.entries(version.data ?? {})){
        data[k] = value(v?.client ?? v)
    }
    const steps = version.processors.filter(p => !Array.isArray(p.sides) || p.sides.includes('client'))
    let n = 0
    for(const p of steps){
        Baixador.checkSignal(signal)
        n++
        onStatus?.(`Instalando o Forge (${n}/${steps.length})`)
        const jar = lib(p.jar)
        const cp = [jar, ...(p.classpath ?? []).map(lib)].join(SEP)
        const args = (p.args ?? []).map(a => {
            const replaced = String(a).replace(/\{(\w+)\}/g, (m, k) => data[k] ?? m)
            return /^\[.+\]$/.test(replaced) ? lib(replaced.slice(1, -1)) : replaced
        })
        await new Promise((resolve, reject) => {
            const proc = child_process.spawn(javaExec, ['-cp', cp, mainClassOf(jar), ...args], { cwd: commonDir })
            let out = ''
            const keep = d => {
                out = (out + d).slice(-4000)
            }
            proc.stdout.on('data', keep)
            proc.stderr.on('data', keep)
            const abort = () => proc.kill()
            signal?.addEventListener('abort', abort)
            proc.on('error', reject)
            proc.on('close', code => {
                signal?.removeEventListener('abort', abort)
                if(signal?.aborted){
                    reject(new Baixador.Cancelado())
                } else if(code === 0){
                    resolve()
                } else {
                    reject(new Error(`Processador do Forge falhou (${code}): ${out.trim().split('\n').slice(-5).join(' | ')}`))
                }
            })
        })
    }
    await fs.outputFile(marker, new Date().toISOString())
}

exports.javaMajor = function(version){
    return Number(version.javaVersion?.majorVersion) || 8
}

exports.install = async function({ commonDir, gameDir, version, javaExec, signal, onStatus = () => {}, onProgress = () => {} }){
    onStatus('Conferindo os arquivos do jogo')
    const index = await loadAssetIndex(commonDir, version, signal)
    const items = [...await collect(commonDir, version), ...assetItems(commonDir, index)]
    const missing = await Baixador.downloadAll(items, { signal, onProgress })
    Baixador.checkSignal(signal)
    await copyLegacyAssets(commonDir, version, gameDir, index)
    await runProcessors(commonDir, version, javaExec, { signal, onStatus })
    return { index, downloaded: missing }
}

function extractNatives(commonDir, version, nativesDir){
    const libs = libDir(commonDir)
    for(const lib of version.libraries ?? []){
        if(!allowed(lib.rules)){
            continue
        }
        let jar = null
        let exclude = ['META-INF/']
        const nat = nativeArtifact(lib)
        if(nat){
            jar = path.join(libs, nat.rel)
            exclude = nat.exclude
        } else if(isNewStyleNative(lib)){
            jar = path.join(libs, libraryArtifact(lib).rel)
        }
        if(jar == null || !fs.existsSync(jar)){
            continue
        }
        for(const entry of new AdmZip(jar).getEntries()){
            if(entry.isDirectory || exclude.some(x => entry.entryName.includes(x)) || /\.(git|sha1)$/.test(entry.entryName)){
                continue
            }
            if(!/\.(dll|so|dylib|jnilib)$/i.test(entry.entryName)){
                continue
            }
            fs.writeFileSync(path.join(nativesDir, path.basename(entry.entryName)), entry.getData())
        }
    }
}

function nativesTarget(version, nativesDir){
    const usesSubdirs = (version.arguments?.jvm ?? []).some(a => typeof a === 'string' && a.includes('${natives_directory}/java'))
    if(!usesSubdirs){
        fs.ensureDirSync(nativesDir)
        return nativesDir
    }
    for(const sub of ['java', 'jna', 'lwjgl', 'netty']){
        fs.ensureDirSync(path.join(nativesDir, sub))
    }
    return path.join(nativesDir, 'java')
}

function classpath(commonDir, version){
    const libs = libDir(commonDir)
    const out = []
    const seen = new Set()
    for(const lib of version.libraries ?? []){
        if(!allowed(lib.rules) || lib.include_in_classpath === false || (lib.natives && !lib.downloads?.artifact)){
            continue
        }
        const p = path.join(libs, libraryArtifact(lib).rel)
        if(!seen.has(p)){
            seen.add(p)
            out.push(p)
        }
    }
    out.push(exports.clientJar(commonDir, version))
    return out
}

function splitArgs(text){
    const out = []
    const re = /"([^"]*)"|'([^']*)'|(\S+)/g
    let m
    while((m = re.exec(String(text ?? ''))) != null){
        out.push(m[1] ?? m[2] ?? m[3])
    }
    return out
}
exports.splitArgs = splitArgs

function expand(list, features){
    const out = []
    for(const item of list ?? []){
        if(typeof item === 'string'){
            out.push(item)
        } else if(item && allowed(item.rules, features)){
            out.push(...(Array.isArray(item.value) ? item.value : [item.value]))
        }
    }
    return out
}

exports.buildArgs = function({ commonDir, gameDir, version, index, nativesDir, account, ramMb, jvmArgs, width, height, fullscreen, launcherVersion, clientToken }){
    const target = nativesTarget(version, nativesDir)
    extractNatives(commonDir, version, target)
    const features = { has_custom_resolution: !fullscreen }
    const vars = {
        auth_player_name: account.displayName,
        version_name: version.id,
        game_directory: gameDir,
        assets_root: path.join(commonDir, 'assets'),
        game_assets: legacyAssetsDir(commonDir, version, gameDir, index) ?? path.join(commonDir, 'assets'),
        assets_index_name: version.assetIndex?.id ?? version.assets,
        auth_uuid: account.uuid,
        auth_access_token: account.accessToken,
        auth_session: account.accessToken,
        user_type: account.type === 'microsoft' ? 'msa' : 'legacy',
        version_type: version.type ?? 'release',
        user_properties: '{}',
        clientid: clientToken ?? '',
        auth_xuid: account.xuid ?? '0',
        resolution_width: String(width),
        resolution_height: String(height),
        natives_directory: nativesDir,
        launcher_name: 'oblyvium-launcher',
        launcher_version: launcherVersion,
        classpath: classpath(commonDir, version).join(SEP),
        classpath_separator: SEP,
        library_directory: libDir(commonDir)
    }
    const sub = s => String(s).replace(/\$\{(\w+)\}/g, (m, k) => vars[k] ?? m)
    const jvm = version.arguments?.jvm
        ? expand(version.arguments.jvm, features)
        : ['-Djava.library.path=${natives_directory}', '-cp', '${classpath}']
    const game = version.arguments?.game
        ? expand(version.arguments.game, features)
        : splitArgs(version.minecraftArguments)
    if(!version.arguments?.game && !fullscreen){
        game.push('--width', '${resolution_width}', '--height', '${resolution_height}')
    }
    if(fullscreen){
        game.push('--fullscreen')
    }
    const logArg = version.logging?.client?.argument && version.logging.client.file
        ? [version.logging.client.argument.replace('${path}', path.join(commonDir, 'assets', 'log_configs', version.logging.client.file.id))]
        : []
    return [
        `-Xmx${ramMb}M`,
        `-Xms${Math.min(ramMb, 1024)}M`,
        ...splitArgs(jvmArgs),
        ...jvm.map(sub),
        ...logArg,
        version.mainClass,
        ...game.map(sub)
    ]
}
