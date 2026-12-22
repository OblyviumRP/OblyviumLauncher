const { ipcMain, safeStorage } = require('electron')
const fs = require('fs')
const path = require('path')
const Vac = require('./vac')

const arquivo = pasta => path.join(pasta, 'vac-ticket.bin')

function registrar(){
    ipcMain.handle('vac:ticket', async (event, conta, modpack, pasta) => {
        fs.rmSync(path.join(pasta, 'vac-ticket.json'), { force: true })
        try {
            const ticket = await Vac.requestTicket(conta, modpack)
            Vac.saveTicket(arquivo(pasta), ticket, safeStorage)
            return { ticket }
        } catch(err) {
            return { falha: Vac.ticketFailure(err), erro: String(err?.message ?? err) }
        }
    })
    ipcMain.handle('vac:reserva', (event, nick, pasta) => Vac.cachedTicket(arquivo(pasta), nick, safeStorage))
    ipcMain.on('vac:abrir', (event, dir) => {
        try {
            event.returnValue = { vac: Vac.unpackVac(dir) }
        } catch(err) {
            event.returnValue = { erro: String(err?.message ?? err) }
        }
    })
}

module.exports = { registrar }
