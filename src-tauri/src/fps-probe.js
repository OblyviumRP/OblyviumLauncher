// Fase 0: quadros por segundo no canto da janela e o pior segundo dos últimos 10.
(() => {
  const box = document.createElement('div')
  box.style.cssText = 'position:fixed;left:4px;bottom:4px;z-index:2147483647;padding:2px 6px;font:12px monospace;background:#000c;color:#0f0;pointer-events:none'
  const last = []
  let frames = 0
  let start = performance.now()
  const tick = (now) => {
    frames++
    if (now - start >= 1000) {
      last.push(Math.round((frames * 1000) / (now - start)))
      if (last.length > 10) last.shift()
      box.textContent = `${last[last.length - 1]} fps · pior ${Math.min(...last)}`
      frames = 0
      start = now
    }
    requestAnimationFrame(tick)
  }
  const show = () => document.body.appendChild(box)
  if (document.readyState === 'loading') addEventListener('DOMContentLoaded', show)
  else show()
  requestAnimationFrame(tick)
})()
