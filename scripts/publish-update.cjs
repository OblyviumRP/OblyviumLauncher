/**
 * Publishes one platform's build to the Oblyvium website, which serves the
 * auto-update feed at launcher.oblyvium.com.br/updates/.
 *
 *   node scripts/publish-update.cjs <dist dir> <latest.yml | latest-mac.yml | latest-linux.yml>
 *
 * Env: LAUNCHER_PUBLISH_URL (default https://staff.oblyvium.com.br) and
 * LAUNCHER_PUBLISH_KEY (the website's LAUNCHER_PUBLISH_KEY).
 *
 * The website checks each latest*.yml against the files it already has, so
 * every file the yml lists (plus its .blockmap, when there is one) goes first
 * and the yml goes last. Files are sent in 8 MB pieces because Cloudflare
 * limits the request size. A file the website already has is skipped:
 * installer names are immutable there, and if the content differs the yml
 * upload fails, which is the signal to bump the version.
 */
const fs   = require('fs')
const path = require('path')

const CHUNK_BYTES = 8 * 1024 * 1024
const RETRIES = 3
const DEFAULT_KEY_FILE = path.join(__dirname, '..', '.release-key.json')

/** File names listed under `files:` in an electron-builder latest*.yml. */
function feedFiles(yml){
    const names = []
    for(const line of yml.split(/\r?\n/)){
        const m = /^\s*-\s*url:\s*(.+?)\s*$/.exec(line)
        if(m) names.push(m[1].replace(/^['"]|['"]$/g, ''))
    }
    return names
}

/** Every file to send for a feed, in order: listed files, their blockmaps, then the feed. */
function publishPlan(distDir, feed){
    const ymlPath = path.join(distDir, feed)
    if(!fs.existsSync(ymlPath)) throw new Error(`${feed} not found in ${distDir}`)
    const files = []
    for(const name of feedFiles(fs.readFileSync(ymlPath, 'utf8'))){
        if(name.includes('/') || name.includes('\\')) throw new Error(`Unexpected path in ${feed}: ${name}`)
        files.push(name)
        if(fs.existsSync(path.join(distDir, `${name}.blockmap`))) files.push(`${name}.blockmap`)
    }
    if(files.length === 0) throw new Error(`${feed} lists no files`)
    return [...files, feed]
}

const sleep = (ms) => new Promise(resolve => setTimeout(resolve, ms))

async function putChunk({ baseUrl, key, name, offset, total, body }){
    const url = `${baseUrl}/api/ci/launcher/updates/${encodeURIComponent(name)}?offset=${offset}&total=${total}`
    const res = await fetch(url, {
        method: 'PUT',
        headers: { 'Authorization': `Launcher ${key}`, 'Content-Type': 'application/octet-stream' },
        body
    })
    const text = await res.text()
    let payload = null
    try { payload = JSON.parse(text) } catch { /* non-JSON error page (proxy, Cloudflare) */ }
    return {
        status: res.status,
        payload,
        // Kept for errors that never reached the website: they tell Cloudflare (server: cloudflare,
        // a cf-ray to look up in Security Events) apart from the origin's proxy.
        server: res.headers.get('server'),
        cfRay: res.headers.get('cf-ray'),
        snippet: payload == null ? text.replace(/\s+/g, ' ').trim().slice(0, 200) : ''
    }
}

function errorText(r){
    const fromSite = r.payload?.error?.message ?? r.payload?.error?.code
    if(fromSite) return fromSite
    const details = [`server: ${r.server ?? 'none'}`, `cf-ray: ${r.cfRay ?? 'none'}`]
    if(r.snippet) details.push(`body: ${r.snippet}`)
    return `HTTP ${r.status} (${details.join(', ')})`
}

/**
 * Sends one file. Returns 'sent' or 'exists'. A failed piece restarts the
 * file from offset 0, which is what the website expects after an error.
 */
async function sendFile({ baseUrl, key, distDir, name, log = console.log }){
    const data = fs.readFileSync(path.join(distDir, name))
    const total = data.length
    for(let attempt = 1; ; attempt++){
        let offset = 0
        let failure = null
        while(offset < total){
            const body = data.subarray(offset, Math.min(offset + CHUNK_BYTES, total))
            let r
            try {
                r = await putChunk({ baseUrl, key, name, offset, total, body })
            } catch(err) {
                failure = { retry: true, message: err.message }
                break
            }
            if(r.status === 409 && offset === 0 && r.payload?.error?.code === 'UPDATE_FILE_EXISTS') return 'exists'
            if(r.status >= 200 && r.status < 300){
                offset += body.length
                continue
            }
            // 429 and 5xx are worth another try; anything else is a real refusal.
            failure = { retry: r.status === 429 || r.status >= 500, message: errorText(r) }
            break
        }
        if(failure == null){
            log(`  sent ${name} (${total} bytes)`)
            return 'sent'
        }
        if(!failure.retry || attempt >= RETRIES) throw new Error(`${name}: ${failure.message}`)
        log(`  ${name}: ${failure.message}, retrying (${attempt}/${RETRIES - 1})`)
        await sleep(5000 * attempt)
    }
}

function feedVersion(yml){
    const m = /^version:\s*['"]?([^'"\s]+)/m.exec(yml)
    if(!m) throw new Error('latest.yml without version')
    return m[1]
}

/** PUT /api/ci/launcher/release-key: registers the version's bundle key (and VAC) on the website. */
async function putReleaseKey({ baseUrl, key, version, releaseKey, vac, log = console.log }){
    const res = await fetch(`${baseUrl}/api/ci/launcher/release-key`, {
        method: 'PUT',
        headers: { 'Authorization': `Launcher ${key}`, 'Content-Type': 'application/json' },
        body: JSON.stringify({ version, key: releaseKey, vac })
    })
    const text = await res.text()
    let payload = null
    try { payload = JSON.parse(text) } catch { payload = null }
    if(res.status < 200 || res.status >= 300){
        throw new Error(`release key: ${errorText({
            status: res.status,
            payload,
            server: res.headers?.get?.('server') ?? null,
            cfRay: res.headers?.get?.('cf-ray') ?? null,
            snippet: payload == null ? text.replace(/\s+/g, ' ').trim().slice(0, 200) : ''
        })}`)
    }
    log(`  registered release key for ${version}`)
}

async function registerReleaseKey({ baseUrl, key, distDir, feed, keyFile = DEFAULT_KEY_FILE, log = console.log }){
    if(feed !== 'latest.yml') return
    const version = feedVersion(fs.readFileSync(path.join(distDir, feed), 'utf8'))
    if(!fs.existsSync(keyFile)) throw new Error(`${keyFile} not found: build with npm run dist:win`)
    const release = JSON.parse(fs.readFileSync(keyFile, 'utf8'))
    if(release.version !== version) throw new Error(`Release key is for ${release.version}, latest.yml is ${version}: rebuild`)
    await putReleaseKey({ baseUrl, key, version, releaseKey: release.key, vac: release.vac, log })
}

async function publish({ distDir, feed, baseUrl, key, keyFile, log = console.log }){
    if(!key) throw new Error('LAUNCHER_PUBLISH_KEY is not set.')
    const plan = publishPlan(distDir, feed)
    log(`Publishing ${feed} to ${baseUrl}: ${plan.join(', ')}`)
    await registerReleaseKey({ baseUrl, key, distDir, feed, keyFile, log })
    for(const name of plan){
        const result = await sendFile({ baseUrl, key, distDir, name, log })
        if(result === 'exists') log(`  ${name} is already on the website, skipped`)
    }
    log(`Published ${feed}.`)
}

module.exports = { feedFiles, feedVersion, publishPlan, registerReleaseKey, putReleaseKey, sendFile, publish, CHUNK_BYTES, errorText }

if(require.main === module){
    const [distDir, feed] = process.argv.slice(2)
    if(!distDir || !feed){
        console.error('Usage: node scripts/publish-update.cjs <dist dir> <latest*.yml>')
        process.exit(2)
    }
    publish({
        distDir,
        feed,
        baseUrl: (process.env.LAUNCHER_PUBLISH_URL || 'https://staff.oblyvium.com.br').replace(/\/+$/, ''),
        key: process.env.LAUNCHER_PUBLISH_KEY
    }).catch(err => {
        console.error(`Publish failed: ${err.message}`)
        process.exit(1)
    })
}
