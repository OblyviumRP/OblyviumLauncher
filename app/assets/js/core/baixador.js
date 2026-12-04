const crypto = require('crypto')
const fs = require('fs-extra')
const got = require('got')
const path = require('path')
const { pipeline } = require('stream/promises')
const { Transform } = require('stream')

class Cancelado extends Error {
    constructor(){
        super('Cancelado pelo jogador')
        this.cancelled = true
    }
}
exports.Cancelado = Cancelado

exports.checkSignal = function(signal){
    if(signal?.aborted){
        throw new Cancelado()
    }
}

function sha1File(file){
    return new Promise((resolve, reject) => {
        const hash = crypto.createHash('sha1')
        fs.createReadStream(file).on('error', reject).on('data', c => hash.update(c)).on('end', () => resolve(hash.digest('hex')))
    })
}

exports.isValid = async function(file, sha1, size){
    try {
        const st = await fs.stat(file)
        if(!st.isFile()){
            return false
        }
        if(sha1){
            return (await sha1File(file)) === String(sha1).toLowerCase()
        }
        return size ? st.size === size : st.size > 0
    } catch {
        return false
    }
}

async function pool(items, limit, fn){
    let next = 0
    const workers = Array.from({ length: Math.min(limit, items.length) }, async () => {
        while(next < items.length){
            const i = next++
            await fn(items[i], i)
        }
    })
    await Promise.all(workers)
}

async function fetchOne(item, signal, onBytes){
    const tmp = `${item.path}.part`
    await fs.ensureDir(path.dirname(item.path))
    const hash = crypto.createHash('sha1')
    let got_ = 0
    const stream = got.stream(item.url, {
        headers: { 'user-agent': 'OblyviumRP/OblyviumLauncher' },
        timeout: { lookup: 10000, connect: 15000, secureConnect: 15000, response: 30000, socket: 60000 },
        retry: 0
    })
    const abort = () => stream.destroy(new Cancelado())
    signal?.addEventListener('abort', abort)
    try {
        await pipeline(stream, new Transform({
            transform(chunk, _enc, cb){
                hash.update(chunk)
                got_ += chunk.length
                onBytes(chunk.length)
                cb(null, chunk)
            }
        }), fs.createWriteStream(tmp))
    } catch(err){
        onBytes(-got_)
        await fs.remove(tmp).catch(() => {})
        throw signal?.aborted ? new Cancelado() : err
    } finally {
        signal?.removeEventListener('abort', abort)
    }
    if(item.sha1 && hash.digest('hex') !== String(item.sha1).toLowerCase()){
        onBytes(-got_)
        await fs.remove(tmp)
        throw new Error(`Arquivo corrompido: ${path.basename(item.path)}`)
    }
    await fs.move(tmp, item.path, { overwrite: true })
}

exports.downloadAll = async function(items, { signal, onProgress = () => {}, concurrency = 12 } = {}){
    const byPath = new Map()
    for(const it of items){
        if(it?.url && it?.path && !byPath.has(it.path)){
            byPath.set(it.path, it)
        }
    }
    const all = [...byPath.values()]
    const missing = []
    let checked = 0
    await pool(all, 24, async it => {
        exports.checkSignal(signal)
        if(!await exports.isValid(it.path, it.sha1, it.size)){
            missing.push(it)
        }
        checked++
        if(checked % 50 === 0){
            onProgress({ phase: 'verify', percent: Math.round((checked / all.length) * 100) })
        }
    })
    exports.checkSignal(signal)
    if(missing.length === 0){
        return 0
    }
    const total = missing.reduce((n, it) => n + (it.size || 0), 0)
    let done = 0
    let last = 0
    const report = n => {
        done += n
        const now = Date.now()
        if(now - last > 150){
            last = now
            onProgress({ phase: 'download', percent: total ? Math.min(100, Math.round((done / total) * 100)) : null, files: missing.length })
        }
    }
    await pool(missing, concurrency, async it => {
        let lastErr = null
        for(let attempt = 0; attempt < 3; attempt++){
            exports.checkSignal(signal)
            try {
                await fetchOne(it, signal, report)
                return
            } catch(err){
                if(err?.cancelled){
                    throw err
                }
                lastErr = err
            }
        }
        throw lastErr
    })
    onProgress({ phase: 'download', percent: 100, files: missing.length })
    return missing.length
}
