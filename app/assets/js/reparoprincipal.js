const { ipcMain, utilityProcess } = require('electron')
const path = require('path')

const RECEPTOR = path.join(__dirname, 'repairreceiver.js')
const receptores = new Map()

function registrar(){
    ipcMain.handle('reparo:abrir', (event, id, nome) => {
        const filho = utilityProcess.fork(RECEPTOR, [nome], { stdio: 'pipe', serviceName: 'Oblyvium reparo' })
        receptores.set(id, filho)
        const avisar = (canal, ...args) => {
            if(!event.sender.isDestroyed()){
                event.sender.send(canal, id, ...args)
            }
        }
        filho.on('message', mensagem => avisar('reparo:mensagem', mensagem))
        for(const fluxo of [filho.stdout, filho.stderr]){
            fluxo?.setEncoding('utf8')
            fluxo?.on('data', dados => avisar('reparo:saida', `${dados}`))
        }
        filho.once('exit', codigo => {
            receptores.delete(id)
            avisar('reparo:fim', codigo)
        })
    })
    ipcMain.on('reparo:enviar', (event, id, mensagem) => receptores.get(id)?.postMessage(mensagem))
    ipcMain.on('reparo:matar', (event, id) => receptores.get(id)?.kill())
}

module.exports = { registrar }
