const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')

test('interactive reinstall keeps the registered directory before checking the running process', () => {
    const hooks = fs.readFileSync(path.join(__dirname, '../src-tauri/nsis/hooks.nsh'), 'utf8')
    const start = hooks.split('Function ObStart')[1].split('FunctionEnd')[0]
    assert.match(start, /Call GetPreviousInstallLocation\s+\$\{If\} \$PreviousInstallDir != ""\s+StrCpy \$INSTDIR \$PreviousInstallDir/)
    assert.match(start, /\$\{If\} \$PreviousInstallDir == ""\s+!insertmacro ObLink .*ObPickFolder .*\s+\$\{EndIf\}/)
})
