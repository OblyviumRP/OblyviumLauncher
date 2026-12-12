const { test, beforeEach, afterEach } = require('node:test')
const assert = require('node:assert')
const fs = require('fs')
const http = require('http')
const os = require('os')
const path = require('path')

const {
    BETA_VERSION_RE, siteName, collect, feedEntry, buildFeed, upload, publishFeed
} = require('../scripts/publish-tauri.cjs')

const KEY = 'chave-de-teste'
const V = '6.0.0-beta.2'
const BASE = 'https://launcher.oblyvium.com.br/updates/'

/** Stand-in for the website: file chunks, release-key and the feed all arrive here. */
function fakeSite({ existing = [], keyStatus = 200 } = {}){
    const requests = []
    const server = http.createServer((req, res) => {
        const chunks = []
        req.on('data', c => chunks.push(c))
        req.on('end', () => {
            const url = new URL(req.url, 'http://x')
            const body = Buffer.concat(chunks)
            const reply = (status, payload) => {
                res.writeHead(status, { 'Content-Type': 'application/json' })
                res.end(JSON.stringify(payload))
            }
            if(req.headers.authorization !== `Launcher ${KEY}`) return reply(401, { error: { code: 'UNAUTHENTICATED' } })
            if(url.pathname === '/api/ci/launcher/release-key'){
                requests.push({ name: 'release-key', body: JSON.parse(body.toString()) })
                if(keyStatus !== 200) return reply(keyStatus, { error: { code: 'VERSION_ALREADY_PUBLISHED' } })
                return reply(200, { data: {} })
            }
            const name = decodeURIComponent(url.pathname.replace('/api/ci/launcher/updates/', ''))
            requests.push({ name, body })
            if(existing.includes(name)) return reply(409, { error: { code: 'UPDATE_FILE_EXISTS' } })
            reply(200, { data: { done: true } })
        })
    })
    return new Promise(resolve => server.listen(0, '127.0.0.1', () => {
        resolve({ server, baseUrl: `http://127.0.0.1:${server.address().port}`, requests })
    }))
}

let tmp
let site
const quiet = () => {}
const w = (rel, content = 'x') => {
    const p = path.join(tmp, rel)
    fs.mkdirSync(path.dirname(p), { recursive: true })
    fs.writeFileSync(p, content)
}

beforeEach(() => { tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'pubtauri-')) })
afterEach(() => {
    if(site) site.server.close()
    site = null
    fs.rmSync(tmp, { recursive: true, force: true })
})

test('BETA_VERSION_RE only takes x.y.z-beta.n', () => {
    assert.ok(BETA_VERSION_RE.test(V))
    assert.ok(!BETA_VERSION_RE.test('6.0.0'))
    assert.ok(!BETA_VERSION_RE.test('v6.0.0-beta.2'))
})

test('siteName swaps spaces and names the universal macOS archive', () => {
    assert.strictEqual(siteName(`Oblyvium Launcher Beta_${V}_x64-setup.exe`, V, 'windows'), `Oblyvium-Launcher-Beta_${V}_x64-setup.exe`)
    assert.strictEqual(siteName('Oblyvium Launcher Beta.app.tar.gz', V, 'macos'), `Oblyvium-Launcher-Beta_${V}_universal.app.tar.gz`)
    assert.strictEqual(siteName('Oblyvium Launcher Beta.app.tar.gz.sig', V, 'macos'), `Oblyvium-Launcher-Beta_${V}_universal.app.tar.gz.sig`)
    assert.strictEqual(siteName(`Oblyvium Launcher Beta_${V}_amd64.AppImage`, V, 'linux'), `Oblyvium-Launcher-Beta_${V}_amd64.AppImage`)
    assert.strictEqual(siteName(`Oblyvium Launcher Beta_${V}_universal.dmg`, V, 'macos'), `Oblyvium-Launcher-Beta_${V}_universal.dmg`)
})

function bundleTree(){
    w(`nsis/Oblyvium Launcher Beta_${V}_x64-setup.exe`)
    w(`nsis/Oblyvium Launcher Beta_${V}_x64-setup.exe.sig`, 'c2ln\n')
    w('macos/Oblyvium Launcher Beta.app.tar.gz')
    w('macos/Oblyvium Launcher Beta.app.tar.gz.sig', 'bWFj\n')
    w(`dmg/Oblyvium Launcher Beta_${V}_universal.dmg`)
    w(`appimage/Oblyvium Launcher Beta_${V}_amd64.AppImage`)
    w(`appimage/Oblyvium Launcher Beta_${V}_amd64.AppImage.sig`, 'bGlu\n')
}

test('collect finds the files of each platform', () => {
    bundleTree()
    const win = collect(tmp, V, 'windows')
    assert.strictEqual(path.basename(win.updater), `Oblyvium Launcher Beta_${V}_x64-setup.exe`)
    assert.strictEqual(path.basename(win.sig), `Oblyvium Launcher Beta_${V}_x64-setup.exe.sig`)
    assert.deepStrictEqual(win.installers, [win.updater])
    const mac = collect(tmp, V, 'macos')
    assert.strictEqual(path.basename(mac.updater), 'Oblyvium Launcher Beta.app.tar.gz')
    assert.deepStrictEqual(mac.installers.map(f => path.basename(f)), ['Oblyvium Launcher Beta.app.tar.gz', `Oblyvium Launcher Beta_${V}_universal.dmg`])
    const lin = collect(tmp, V, 'linux')
    assert.strictEqual(path.basename(lin.updater), `Oblyvium Launcher Beta_${V}_amd64.AppImage`)
})

test('collect throws on a missing .sig or an installer without the version', () => {
    bundleTree()
    fs.rmSync(path.join(tmp, 'appimage', `Oblyvium Launcher Beta_${V}_amd64.AppImage.sig`))
    assert.throws(() => collect(tmp, V, 'linux'), /\.sig/)
    assert.throws(() => collect(tmp, '6.0.0-beta.3', 'windows'), /6\.0\.0-beta\.3/)
})

test('entry uses the renamed file and its own signature', () => {
    const e = feedEntry('macos', `Oblyvium-Launcher-Beta_${V}_universal.app.tar.gz`, 'c2ln\n')
    const url = `${BASE}Oblyvium-Launcher-Beta_${V}_universal.app.tar.gz`
    assert.deepStrictEqual(e, {
        'darwin-aarch64': { url, signature: 'c2ln' },
        'darwin-x86_64': { url, signature: 'c2ln' }
    })
})

const allEntries = () => [
    feedEntry('windows', 'a.exe', 'w'),
    feedEntry('macos', 'b.app.tar.gz', 'm'),
    feedEntry('linux', 'c.AppImage', 'l')
]

test('buildFeed refuses versions that are not beta', () => {
    assert.throws(() => buildFeed('6.0.0', allEntries(), new Date()), /6\.0\.0/)
    assert.throws(() => buildFeed(`v${V}`, allEntries(), new Date()), /beta/)
})

test('feed refuses missing platforms', () => {
    assert.throws(() => buildFeed(V, [feedEntry('windows', 'a.exe', 'w')], new Date()), /darwin-aarch64.*linux-x86_64/)
    const now = new Date('2026-12-11T10:00:00Z')
    const feed = buildFeed(V, allEntries(), now)
    assert.deepStrictEqual(Object.keys(feed.platforms).sort(), ['darwin-aarch64', 'darwin-x86_64', 'linux-x86_64', 'windows-x86_64'])
    assert.strictEqual(feed.pub_date, now.toISOString())
    assert.strictEqual(feed.version, V)
    assert.strictEqual(feed.notes, '')
})

test('upload sends site names, installer before sig, and writes the entry', async () => {
    bundleTree()
    site = await fakeSite()
    const entryOut = path.join(tmp, 'out', 'windows.json')
    await upload({ baseUrl: site.baseUrl, key: KEY, bundleDir: tmp, version: V, platform: 'windows', entryOut, log: quiet })
    assert.deepStrictEqual(site.requests.map(r => r.name), [`Oblyvium-Launcher-Beta_${V}_x64-setup.exe`, `Oblyvium-Launcher-Beta_${V}_x64-setup.exe.sig`])
    assert.deepStrictEqual(JSON.parse(fs.readFileSync(entryOut, 'utf8')), feedEntry('windows', `Oblyvium-Launcher-Beta_${V}_x64-setup.exe`, 'c2ln'))
})

for(const [label, existing] of [['installer', `Oblyvium-Launcher-Beta_${V}_x64-setup.exe`], ['sig', `Oblyvium-Launcher-Beta_${V}_x64-setup.exe.sig`]]){
    test(`upload refuses a version whose ${label} is already on the website`, async () => {
        bundleTree()
        site = await fakeSite({ existing: [existing] })
        const entryOut = path.join(tmp, 'out', 'windows.json')
        await assert.rejects(
            upload({ baseUrl: site.baseUrl, key: KEY, bundleDir: tmp, version: V, platform: 'windows', entryOut, log: quiet }),
            { message: `${existing} is already on the website: this version was partly published before; publish the next beta number instead.` })
        assert.ok(!fs.existsSync(entryOut))
    })
}

test('upload on macOS sends the dmg and the renamed archive', async () => {
    bundleTree()
    site = await fakeSite()
    const entryOut = path.join(tmp, 'mac.json')
    await upload({ baseUrl: site.baseUrl, key: KEY, bundleDir: tmp, version: V, platform: 'macos', entryOut, log: quiet })
    const names = site.requests.map(r => r.name)
    assert.ok(names.includes(`Oblyvium-Launcher-Beta_${V}_universal.dmg`))
    assert.strictEqual(names.at(-1), `Oblyvium-Launcher-Beta_${V}_universal.app.tar.gz.sig`)
    assert.ok(!names.includes('release-key') && !names.some(n => n.startsWith('latest')))
})

function entriesDir(){
    const dir = path.join(tmp, 'entries')
    fs.mkdirSync(dir)
    const [win, mac, lin] = allEntries()
    fs.writeFileSync(path.join(dir, 'windows.json'), JSON.stringify(win))
    fs.writeFileSync(path.join(dir, 'macos.json'), JSON.stringify(mac))
    fs.writeFileSync(path.join(dir, 'linux.json'), JSON.stringify(lin))
    return dir
}
const releaseKeyFile = (version = V) => {
    const f = path.join(tmp, 'release-key.json')
    fs.writeFileSync(f, JSON.stringify({ version, key: 'k', vac: 'v' }))
    return f
}

test('publishFeed registers the key before sending the feed', async () => {
    site = await fakeSite()
    await publishFeed({ baseUrl: site.baseUrl, key: KEY, entriesDir: entriesDir(), version: V, releaseKeyFile: releaseKeyFile(), log: quiet })
    assert.deepStrictEqual(site.requests.map(r => r.name), ['release-key', 'latest-tauri-beta.json'])
    assert.deepStrictEqual(site.requests[0].body, { version: V, key: 'k', vac: 'v' })
    assert.strictEqual(JSON.parse(site.requests[1].body.toString()).version, V)
})

test('publishFeed stops when the key is refused and does not send the feed', async () => {
    site = await fakeSite({ keyStatus: 409 })
    await assert.rejects(
        publishFeed({ baseUrl: site.baseUrl, key: KEY, entriesDir: entriesDir(), version: V, releaseKeyFile: releaseKeyFile(), log: quiet }),
        /VERSION_ALREADY_PUBLISHED/
    )
    assert.deepStrictEqual(site.requests.map(r => r.name), ['release-key'])
})

test('publishFeed throws before any request when release-key.json is for another version', async () => {
    site = await fakeSite()
    await assert.rejects(
        publishFeed({ baseUrl: site.baseUrl, key: KEY, entriesDir: entriesDir(), version: V, releaseKeyFile: releaseKeyFile('6.0.0-beta.1'), log: quiet }),
        /6\.0\.0-beta\.1/
    )
    assert.strictEqual(site.requests.length, 0)
})
