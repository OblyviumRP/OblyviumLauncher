const { test } = require('node:test')
const assert = require('node:assert')
const { oldDriverFrom } = require('../app/assets/js/inteldriver')

const PASTA = 'C:\\Windows\\System32\\DriverStore\\FileRepository\\'

test('acusa o driver da geração 7 anterior ao que o Sodium exige', () => {
    assert.strictEqual(oldDriverFrom('ig7icd64.dll|10.18.10.4425\r\n'), '10.18.10.4425')
    assert.strictEqual(oldDriverFrom(`${PASTA}igdlh64.inf\\ig7icd64.dll|9.17.10.4229\r\n`), '9.17.10.4229')
})

test('libera o driver exigido ou mais novo e outras gerações', () => {
    assert.strictEqual(oldDriverFrom('ig7icd64.dll|10.18.10.5161\r\n'), null)
    assert.strictEqual(oldDriverFrom('ig7icd64.dll|10.18.14.4000\r\n'), null)
    assert.strictEqual(oldDriverFrom('ig9icd64.dll|27.20.100.8681\r\n'), null)
})

test('não bloqueia quem tem outra placa nem quando a leitura falha', () => {
    assert.strictEqual(oldDriverFrom(`ig7icd64.dll|10.18.10.4425\r\n${PASTA}nvmdi.inf\\nvoglv64.dll|32.0.16.2147\r\n`), null)
    assert.strictEqual(oldDriverFrom('|\r\n'), null)
    assert.strictEqual(oldDriverFrom('ig7icd64.dll|\r\n'), null)
    assert.strictEqual(oldDriverFrom(''), null)
    assert.strictEqual(oldDriverFrom(undefined), null)
})
