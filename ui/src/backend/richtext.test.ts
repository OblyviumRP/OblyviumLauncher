// @vitest-environment jsdom
import { describe, expect, it } from 'vitest'
import { render } from './richtext'

describe('render', () => {
  it('markdown vira HTML', () => {
    expect(render('# Oi\n\n**forte**')).toBe('<h1>Oi</h1>\n<p><strong>forte</strong></p>\n')
  })

  it('tira script, evento, estilo e frame', () => {
    const out = render('<script>alert(1)</script><img src="https://a.com/x.png" onerror="alert(1)"><p style="color:red">t</p><iframe src="https://a.com"></iframe>')
    expect(out).not.toMatch(/script|onerror|style|iframe/i)
    expect(out).toContain('src="https://a.com/x.png"')
    expect(out).toContain('loading="lazy"')
  })

  it('só https sobrevive em href e src, normalizado', () => {
    const out = render('[a](javascript:alert(1)) [b](http://x.com) [c](HTTPS://x.com/p) <img src="data:image/png;base64,AA">')
    expect(out).not.toMatch(/javascript:|http:\/\/|data:/i)
    expect(out).toContain('href="https://x.com/p"')
    expect(out).toContain('rel="noopener noreferrer"')
  })

  it('esquema com tab não engana', () => {
    expect(render('<a href="java\tscript:alert(1)">x</a>')).toBe('<p><a rel="noopener noreferrer">x</a></p>\n')
  })

  it('vazio e nulo dão texto vazio', () => {
    expect(render(undefined)).toBe('')
    expect(render(null)).toBe('')
  })
})
