// O richtext.js da 5.x: a descrição do projeto (Markdown que pode ter HTML) vira HTML seguro. A janela fala com o
// Rust, então nada executável pode sobrar: sem script, frame, estilo, evento ou endereço que não seja https.
import DOMPurify from 'dompurify'
import { marked } from 'marked'

const ALLOWED_TAGS = [
  'a', 'b', 'blockquote', 'br', 'center', 'code', 'del', 'details', 'div', 'em',
  'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'hr', 'i', 'img', 'li', 'ol', 'p', 'pre',
  's', 'span', 'strong', 'sub', 'summary', 'sup', 'table', 'tbody', 'td', 'th',
  'thead', 'tr', 'u', 'ul',
]
const ALLOWED_ATTR = ['href', 'src', 'alt', 'title', 'width', 'height', 'align']

// O DOMPurify testa o ALLOWED_URI_REGEXP sem caixa e sem espaços, mas guarda o valor original. Relê como o
// navegador vai ler e guarda só o https normalizado (esquema minúsculo, sem tab).
function safeHttps(value: string | null): string | null {
  try {
    const url = new URL(value ?? '')
    return url.protocol === 'https:' ? url.href : null
  } catch {
    return null
  }
}

DOMPurify.addHook('afterSanitizeAttributes', (node) => {
  for (const attr of ['href', 'src']) {
    if (node.hasAttribute(attr)) {
      const safe = safeHttps(node.getAttribute(attr))
      if (safe) node.setAttribute(attr, safe)
      else node.removeAttribute(attr)
    }
  }
  if (node.tagName === 'IMG') node.setAttribute('loading', 'lazy')
  if (node.tagName === 'A') node.setAttribute('rel', 'noopener noreferrer')
})

/** Markdown (ou HTML) de fora vira HTML seguro para `innerHTML`. */
export function render(markdown: unknown): string {
  const html = marked.parse(String(markdown ?? ''), { gfm: true, async: false }) as string
  return DOMPurify.sanitize(html, { ALLOWED_TAGS, ALLOWED_ATTR, ALLOWED_URI_REGEXP: /^https:\/\//i })
}
