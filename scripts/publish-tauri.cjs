/**
 * Publishes the Tauri beta to the Oblyvium website (launcher.oblyvium.com.br/updates/).
 *
 *   node scripts/publish-tauri.cjs upload <bundleDir> <windows|macos|linux> <version> <entryOut>
 *   node scripts/publish-tauri.cjs feed <entriesDir> <version> <releaseKeyFile>
 *
 * `upload` runs once per platform build: it sends the installers and the .sig
 * under the website's file names and writes that platform's feed entry to
 * <entryOut>. `feed` runs once after the three builds: it reads every *.json
 * in <entriesDir>, registers the release key and sends latest-tauri-beta.json
 * last. Env: LAUNCHER_PUBLISH_URL (default https://staff.oblyvium.com.br) and
 * LAUNCHER_PUBLISH_KEY.
 */
const fs   = require('fs')
const os   = require('os')
const path = require('path')
const { sendFile, putReleaseKey, CHUNK_BYTES } = require('./publish-update.cjs')

const BETA_VERSION_RE = /^\d+\.\d+\.\d+-beta\.\d+$/
const PUBLIC_URL = 'https://launcher.oblyvium.com.br/updates/'
const FEED_NAME = 'latest-tauri-beta.json'
const PLATFORMS = ['windows', 'macos', 'linux']
const REQUIRED = ['windows-x86_64', 'darwin-aarch64', 'linux-x86_64']

function assertPlatform(platform){
    if(!PLATFORMS.includes(platform)) throw new Error(`Unknown platform ${platform} (expected ${PLATFORMS.join(', ')})`)
}

/** File name on the website: spaces become hyphens; the macOS archive gets the version and "universal". */
function siteName(file, version, platform){
    const name = file.replace(/ /g, '-')
    if(platform !== 'macos') return name
    return name.replace(/\.app\.tar\.gz(\.sig)?$/, (_, sig) => `_${version}_universal.app.tar.gz${sig ?? ''}`)
}

/** The single file in `dir` whose name ends with `suffix`. */
function findOne(bundleDir, sub, suffix){
    const dir = path.join(bundleDir, sub)
    const found = fs.existsSync(dir) ? fs.readdirSync(dir).filter(f => f.endsWith(suffix)) : []
    if(found.length !== 1) throw new Error(`Expected one *${suffix} in ${dir}, found ${found.length}`)
    return path.join(dir, found[0])
}

function collect(bundleDir, version, platform){
    assertPlatform(platform)
    const [sub, suffix] = { windows: ['nsis', '.exe'], macos: ['macos', '.app.tar.gz'], linux: ['appimage', '.AppImage'] }[platform]
    const updater = findOne(bundleDir, sub, suffix)
    const sig = `${updater}.sig`
    if(!fs.existsSync(sig)) throw new Error(`Missing signature file ${sig}`)
    const installers = [updater]
    if(platform === 'macos') installers.push(findOne(bundleDir, 'dmg', '.dmg'))
    for(const file of installers){
        // The Tauri updater archive is named without a version, so only installers are checked.
        if(file !== updater || platform !== 'macos'){
            if(!path.basename(file).includes(version)) throw new Error(`${path.basename(file)} does not contain version ${version}`)
        }
    }
    return { installers, updater, sig }
}

function feedEntry(platform, updaterName, sigText){
    assertPlatform(platform)
    const keys = { windows: ['windows-x86_64'], macos: ['darwin-aarch64', 'darwin-x86_64'], linux: ['linux-x86_64'] }[platform]
    const value = { url: PUBLIC_URL + encodeURIComponent(updaterName), signature: sigText.trim() }
    return Object.fromEntries(keys.map(k => [k, { ...value }]))
}

function buildFeed(version, entries, now){
    if(!BETA_VERSION_RE.test(version)) throw new Error(`Version ${version} is not x.y.z-beta.n (no leading "v")`)
    const platforms = Object.assign({}, ...entries)
    const missing = REQUIRED.filter(k => !platforms[k])
    if(missing.length) throw new Error(`Feed is missing platforms: ${missing.join(', ')}`)
    return { version, notes: '', pub_date: now.toISOString(), platforms }
}

/** Sends `files` (path -> site name) by copying each into a temp dir under its site name. */
async function sendRenamed({ baseUrl, key, files, log }){
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'publish-tauri-'))
    try {
        for(const [src, name] of files){
            fs.copyFileSync(src, path.join(tmp, name))
            const result = await sendFile({ baseUrl, key, distDir: tmp, name, log })
            // Tauri builds are not reproducible: a file left over from an earlier run would not match the new .sig.
            if(result === 'exists') throw new Error(`${name} is already on the website: this version was partly published before; publish the next beta number instead.`)
        }
    } finally {
        fs.rmSync(tmp, { recursive: true, force: true })
    }
}

async function upload({ baseUrl, key, bundleDir, version, platform, entryOut, log = console.log }){
    if(!key) throw new Error('LAUNCHER_PUBLISH_KEY is not set.')
    if(!BETA_VERSION_RE.test(version)) throw new Error(`Version ${version} is not x.y.z-beta.n (no leading "v")`)
    const { installers, updater, sig } = collect(bundleDir, version, platform)
    const files = [...installers, sig].map(f => [f, siteName(path.basename(f), version, platform)])
    log(`Uploading ${platform} ${version}: ${files.map(f => f[1]).join(', ')}`)
    await sendRenamed({ baseUrl, key, files, log })
    const entry = feedEntry(platform, siteName(path.basename(updater), version, platform), fs.readFileSync(sig, 'utf8'))
    fs.mkdirSync(path.dirname(path.resolve(entryOut)), { recursive: true })
    fs.writeFileSync(entryOut, JSON.stringify(entry, null, 2))
}

async function publishFeed({ baseUrl, key, entriesDir, version, releaseKeyFile, log = console.log }){
    if(!key) throw new Error('LAUNCHER_PUBLISH_KEY is not set.')
    const entries = fs.readdirSync(entriesDir).filter(f => f.endsWith('.json'))
        .map(f => JSON.parse(fs.readFileSync(path.join(entriesDir, f), 'utf8')))
    const feed = buildFeed(version, entries, new Date())
    if(!fs.existsSync(releaseKeyFile)) throw new Error(`${releaseKeyFile} not found`)
    const release = JSON.parse(fs.readFileSync(releaseKeyFile, 'utf8'))
    if(release.version !== version) throw new Error(`Release key is for ${release.version}, feed is ${version}: rebuild`)
    // The website refuses a second key for a published version; that error stops here, before the feed.
    await putReleaseKey({ baseUrl, key, version, releaseKey: release.key, vac: release.vac, log })
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'publish-tauri-feed-'))
    try {
        fs.writeFileSync(path.join(tmp, FEED_NAME), JSON.stringify(feed, null, 2))
        await sendFile({ baseUrl, key, distDir: tmp, name: FEED_NAME, log })
    } finally {
        fs.rmSync(tmp, { recursive: true, force: true })
    }
    log(`Published ${FEED_NAME} for ${version}.`)
}

module.exports = { BETA_VERSION_RE, siteName, collect, feedEntry, buildFeed, upload, publishFeed, CHUNK_BYTES }

if(require.main === module){
    const [cmd, ...args] = process.argv.slice(2)
    const common = {
        baseUrl: (process.env.LAUNCHER_PUBLISH_URL || 'https://staff.oblyvium.com.br').replace(/\/+$/, ''),
        key: process.env.LAUNCHER_PUBLISH_KEY
    }
    let run
    if(cmd === 'upload' && args.length === 4){
        const [bundleDir, platform, version, entryOut] = args
        run = upload({ ...common, bundleDir, platform, version, entryOut })
    } else if(cmd === 'feed' && args.length === 3){
        const [entriesDir, version, releaseKeyFile] = args
        run = publishFeed({ ...common, entriesDir, version, releaseKeyFile })
    } else {
        console.error('Usage: node scripts/publish-tauri.cjs upload <bundleDir> <platform> <version> <entryOut>\n       node scripts/publish-tauri.cjs feed <entriesDir> <version> <releaseKeyFile>')
        process.exit(2)
    }
    run.catch(err => {
        console.error(`Publish failed: ${err.message}`)
        process.exit(1)
    })
}
