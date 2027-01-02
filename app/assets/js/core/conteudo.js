const crypto = require('crypto')
const fs = require('fs-extra')
const got = require('got')
const path = require('path')
const { LoggerUtil } = require('helios-core')

const logger = LoggerUtil.getLogger('Conteudo')

const BASE = 'https://launcher.oblyvium.com.br/conteudo/'
const CHAVES = [
    'MCowBQYDK2VwAyEAAM3cikwPnorZmBSPZJgucGPI3hutH7zpg2fmw5SSmHM=',
    'MCowBQYDK2VwAyEAKdewBz5AHOuwJ9ImHCOlCQ5xgV8IXAr0JgLCObKQ5AA='
]
const CHAVES_REDE = [
    'MCowBQYDK2VwAyEADRvqKApqa6Bs050Je1rm3Pdfm7AQnWG3Q9nAo5avaEY='
]
const SHA1 = /^[0-9a-f]{40}$/
const SIMULTANEOS = 12
const HASH = /^[0-9a-f]{64}$/

function sha256(buffer){
    return crypto.createHash('sha256').update(buffer).digest('hex')
}

function assinaturaConfere(dados, assinatura, chaves = CHAVES){
    const bruta = Buffer.from(assinatura.trim(), 'base64')
    return chaves.some(chave => {
        try {
            const publica = crypto.createPublicKey({ key: Buffer.from(chave, 'base64'), format: 'der', type: 'spki' })
            return crypto.verify(null, dados, publica, bruta)
        } catch {
            return false
        }
    })
}

function lerManifesto(texto){
    const linhas = texto.split('\n')
    if(linhas[0] !== 'oblyvium-manifesto 1'){
        throw new Error('manifesto inválido')
    }
    const arquivos = []
    for(const linha of linhas.slice(4)){
        if(linha === '') continue
        const partes = linha.split(' ')
        if(partes.length < 4 || partes[0] !== 'arquivo' || !HASH.test(partes[1])){
            throw new Error('linha inválida no manifesto: ' + linha)
        }
        arquivos.push({ sha256: partes[1], tamanho: Number(partes[2]), caminho: partes.slice(3).join(' ') })
    }
    return arquivos
}

async function baixar(url, signal){
    if(signal?.aborted){
        throw new Error('cancelado')
    }
    const resposta = await got(url, { responseType: 'buffer', timeout: { request: 120000 }, retry: { limit: 2 }, headers: { 'cache-control': 'no-cache' } })
    if(signal?.aborted){
        throw new Error('cancelado')
    }
    return resposta.body
}

function registrar(texto){
    try {
        const { app } = require('@electron/remote')
        fs.appendFileSync(path.join(app.getPath('userData'), 'conteudo.log'), '[' + new Date().toISOString() + '] ' + texto + '\n')
    } catch {
        return
    }
}

function caminhoNaLoja(raiz, hash){
    return path.join(raiz, 'loja', hash.slice(0, 2), hash)
}

async function limparAbertos(raiz, manifestos){
    const usados = new Set(manifestos.flatMap(m => m.arquivos.map(a => a.sha256)))
    const hashes = new Set(manifestos.map(m => m.hash))
    let apagados = 0
    const loja = path.join(raiz, 'loja')
    for(const pasta of await fs.readdir(loja)){
        if(!/^[0-9a-f]{2}$/.test(pasta)) continue
        for(const nome of await fs.readdir(path.join(loja, pasta))){
            if(HASH.test(nome) && !usados.has(nome)){
                await fs.remove(path.join(loja, pasta, nome))
                apagados++
            }
        }
    }
    for(const nome of await fs.readdir(path.join(raiz, 'manifestos'))){
        const partes = /^([0-9a-f]{64})\.manifesto(\.sig)?$/.exec(nome)
        if(partes && !hashes.has(partes[1])){
            await fs.remove(path.join(raiz, 'manifestos', nome))
        }
    }
    const conteudo = path.join(raiz, 'conteudo')
    for(const nome of await fs.pathExists(conteudo) ? await fs.readdir(conteudo) : []){
        if(/^\d+-(lobby|release)$/.test(nome)){
            await fs.remove(path.join(conteudo, nome))
        }
    }
    return apagados
}

async function sincronizar(gameDir, h, signal){
    const raiz = path.join(gameDir, 'oblyvium')
    let emUso
    try {
        emUso = (await baixar(BASE + 'em-uso.txt', signal)).toString('utf8').split('\n').map(l => l.trim()).filter(l => HASH.test(l))
    } catch(err) {
        logger.warn('Conteúdo: lista de manifestos indisponível, o jogo abre com o que já está na instância.', err.message)
        registrar('loja: lista indisponível: ' + err.message)
        return false
    }
    const manifestos = []
    for(const hash of emUso){
        const destino = path.join(raiz, 'manifestos', hash + '.manifesto')
        try {
            let dados
            let assinatura
            if(await fs.pathExists(destino) && await fs.pathExists(destino + '.sig')){
                dados = await fs.readFile(destino)
                assinatura = await fs.readFile(destino + '.sig', 'utf8')
            } else {
                dados = await baixar(BASE + 'manifestos/' + hash + '.manifesto', signal)
                assinatura = (await baixar(BASE + 'manifestos/' + hash + '.manifesto.sig', signal)).toString('utf8')
            }
            if(sha256(dados) !== hash || !assinaturaConfere(dados, assinatura)){
                logger.warn('Conteúdo: manifesto ' + hash + ' com assinatura ou hash inválido; ignorado.')
                continue
            }
            await fs.outputFile(destino, dados)
            await fs.outputFile(destino + '.sig', assinatura)
            manifestos.push({ hash, arquivos: lerManifesto(dados.toString('utf8')) })
        } catch(err) {
            logger.warn('Conteúdo: manifesto ' + hash + ' não baixado.', err.message)
        }
    }
    const faltam = new Map()
    for(const manifesto of manifestos){
        for(const arquivo of manifesto.arquivos){
            if(!faltam.has(arquivo.sha256) && !await fs.pathExists(caminhoNaLoja(raiz, arquivo.sha256))){
                faltam.set(arquivo.sha256, arquivo.tamanho)
            }
        }
    }
    const total = [...faltam.values()].reduce((a, b) => a + b, 0)
    let feito = 0
    if(faltam.size > 0){
        h.onStatus('Baixando o conteúdo do Oblyvium')
    }
    const fila = [...faltam.keys()]
    const trabalhar = async () => {
        while(fila.length > 0){
            const hash = fila.pop()
            const dados = await baixar(BASE + 'loja/' + hash.slice(0, 2) + '/' + hash, signal)
            if(sha256(dados) !== hash){
                throw new Error('arquivo ' + hash + ' chegou diferente')
            }
            const destino = caminhoNaLoja(raiz, hash)
            await fs.outputFile(destino + '.tmp', dados)
            await fs.move(destino + '.tmp', destino, { overwrite: true })
            feito += dados.length
            if(total > 0){
                h.onProgress({ phase: 'conteudo', percent: Math.min(100, Math.round(feito * 100 / total)) })
            }
        }
    }
    await Promise.all(Array.from({ length: Math.min(SIMULTANEOS, fila.length) }, trabalhar))
    await fs.outputFile(path.join(raiz, 'em-uso.txt'), manifestos.map(m => m.hash).join('\n') + '\n')
    if(manifestos.length > 0 && manifestos.length === emUso.length && manifestos.every(m => m.arquivos.some(a => a.caminho === 'indice'))){
        try {
            registrar('loja: ' + await limparAbertos(raiz, manifestos) + ' arquivo(s) antigo(s) apagado(s)')
        } catch(err) {
            logger.warn('Conteúdo: arquivos antigos não apagados.', err.message)
        }
    }
    logger.info('Conteúdo: ' + manifestos.length + ' manifesto(s), ' + faltam.size + ' arquivo(s) baixado(s).')
    registrar('loja: ' + manifestos.length + ' manifesto(s), ' + faltam.size + ' arquivo(s) baixado(s) em ' + raiz)
    return true
}

function lerRede(texto){
    const linhas = texto.split('\n').map(l => l.trim()).filter(l => l !== '')
    if(linhas[0] !== 'oblyvium-rede 1'){
        throw new Error('lista do pack da rede inválida')
    }
    let pack = null
    const cobre = []
    for(const linha of linhas.slice(1)){
        const partes = linha.split(' ')
        if(partes[0] === 'pack' && partes.length === 3 && HASH.test(partes[1])){
            pack = { sha256: partes[1], tamanho: Number(partes[2]) }
        } else if(partes[0] === 'cobre' && partes.length === 2 && SHA1.test(partes[1])){
            cobre.push(partes[1])
        } else {
            throw new Error('linha inválida na lista do pack da rede: ' + linha)
        }
    }
    if(pack == null){
        throw new Error('lista do pack da rede sem pack')
    }
    return { pack, cobre }
}

async function sincronizarRede(gameDir, h, signal){
    const pasta = path.join(gameDir, 'oblyvium', 'conteudo', 'rede')
    registrar('rede: sincronizando ' + pasta)
    let rede
    try {
        const lista = await baixar(BASE + 'rede/atual.txt', signal)
        const assinatura = (await baixar(BASE + 'rede/atual.txt.sig', signal)).toString('utf8')
        if(!assinaturaConfere(lista, assinatura, CHAVES_REDE)){
            logger.warn('Pack da rede: assinatura inválida; o jogo abre com o que já está na instância.')
            registrar('rede: assinatura inválida')
            return false
        }
        rede = lerRede(lista.toString('utf8'))
    } catch(err) {
        logger.warn('Pack da rede: lista indisponível, o jogo abre com o que já está na instância.', err.message)
        registrar('rede: lista indisponível: ' + err.message)
        return false
    }
    const principal = path.join(pasta, 'principal.zip')
    const atual = await fs.pathExists(principal) ? sha256(await fs.readFile(principal)) : null
    if(atual !== rede.pack.sha256){
        h.onStatus('Baixando as texturas do Oblyvium')
        const dados = await baixar(BASE + 'rede/' + rede.pack.sha256 + '.zip', signal)
        if(sha256(dados) !== rede.pack.sha256){
            throw new Error('pack da rede chegou diferente')
        }
        await fs.outputFile(principal + '.tmp', dados)
        await fs.move(principal + '.tmp', principal, { overwrite: true })
    }
    await fs.outputFile(path.join(pasta, 'cobre.txt'), rede.cobre.join('\n') + '\n')
    logger.info('Pack da rede ' + rede.pack.sha256 + (atual === rede.pack.sha256 ? ' já estava na instância.' : ' baixado.'))
    registrar('rede: ' + rede.pack.sha256 + (atual === rede.pack.sha256 ? ' já estava' : ' baixado') + ' em ' + pasta)
    return true
}

module.exports = { limparAbertos, sincronizar, sincronizarRede, assinaturaConfere, lerManifesto, lerRede }
