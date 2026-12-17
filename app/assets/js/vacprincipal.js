const { ipcMain } = require('electron')
const Vac = require('./vac')

function registrar(){
    ipcMain.handle('vac:ticket', async (event, conta, modpack) => {
        try {
            return { ticket: await Vac.requestTicket(conta, modpack) }
        } catch(err) {
            return { falha: Vac.ticketFailure(err), erro: String(err?.message ?? err) }
        }
    })
    ipcMain.on('vac:abrir', (event, dir) => {
        try {
            event.returnValue = { vac: Vac.unpackVac(dir) }
        } catch(err) {
            event.returnValue = { erro: String(err?.message ?? err) }
        }
    })
}

module.exports = { registrar }
