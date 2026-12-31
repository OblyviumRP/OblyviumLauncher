const { execFile } = require('child_process')
const { promisify } = require('util')

const run = promisify(execFile)

const REQUIRED_BUILD = 5161

const PROBE_PS = '$ErrorActionPreference="Stop";$r="HKLM:\\SYSTEM\\CurrentControlSet\\";'
    + 'Get-CimInstance Win32_VideoController|ForEach-Object{try{'
    + '$d=(Get-ItemProperty ($r+"Enum\\"+$_.PNPDeviceID)).Driver;'
    + '$k=Get-ItemProperty ($r+"Control\\Class\\"+$d);'
    + '"{0}|{1}" -f @($k.OpenGLDriverName)[0],$k.DriverVersion}catch{"|"}}'

let clear = false

function oldDriverFrom(stdout){
    const adapters = String(stdout ?? '').split(/\r?\n/).filter(line => line.includes('|')).map(line => {
        const [icd, version] = line.trim().split('|')
        return { icd: icd.split(/[\\/]/).pop().toLowerCase(), version }
    })
    if(adapters.length === 0 || adapters.some(a => !/^ig7icd(32|64)(\.dll)?$/.test(a.icd))) return null
    for(const { version } of adapters){
        const m = /^\d+\.\d+\.(\d+)\.(\d+)$/.exec(version)
        if(m != null && Number(m[1]) === 10 && Number(m[2]) < REQUIRED_BUILD) return version
    }
    return null
}

async function oldIntelDriver(){
    if(process.platform !== 'win32' || clear) return null
    try {
        const { stdout } = await run('powershell', ['-NoProfile', '-NonInteractive', '-Command', PROBE_PS], { windowsHide: true, timeout: 20000 })
        const version = oldDriverFrom(stdout)
        clear = version == null
        return version
    } catch {
        return null
    }
}

module.exports = { oldDriverFrom, oldIntelDriver }
