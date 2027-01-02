const { test } = require('node:test')
const assert = require('node:assert/strict')
const { launchEnv } = require('../app/assets/js/launchenv')

test('ambiente do jogo sem opções da JVM nem LD_AUDIT', () => {
    const env = launchEnv({ PATH: '/usr/bin', JAVA_TOOL_OPTIONS: '-javaagent:x.jar', _java_options: '-Xmx1G', LD_AUDIT: '/tmp/a.so' })
    assert.deepEqual(env, { PATH: '/usr/bin' })
})

test('LD_PRELOAD fica só com as bibliotecas aceitas', () => {
    const env = launchEnv({ LD_PRELOAD: '/usr/lib/libMangoHud.so:/home/a/cheat.so libgamemodeauto.so.0 /home/a/.local/share/Steam/ubuntu12_64/gameoverlayrenderer.so' })
    assert.equal(env.LD_PRELOAD, '/usr/lib/libMangoHud.so:libgamemodeauto.so.0:/home/a/.local/share/Steam/ubuntu12_64/gameoverlayrenderer.so')
    assert.equal('LD_PRELOAD' in launchEnv({ LD_PRELOAD: '/home/a/cheat.so' }), false)
})

test('a chave do conteúdo só entra quando vem do launcher', () => {
    assert.equal('OBLYVIUM_CONTEUDO_CHAVE' in launchEnv({ OBLYVIUM_CONTEUDO_CHAVE: 'de-fora' }), false)
    assert.equal(launchEnv({ OBLYVIUM_CONTEUDO_CHAVE: 'de-fora' }, 'certa').OBLYVIUM_CONTEUDO_CHAVE, 'certa')
})
