import type { ServerInfo, SiteServer } from '@/backend'
import { locale, t } from '@/i18n'

// O mesmo servidor sai em mais de um pacote (Vulkan e Leve), com o mesmo endereço: na tela é um só, com a escolha da versão.

/** Um servidor sem endereço nunca se junta a outro. */
export const groupKey = (s: ServerInfo) => s.address?.toLowerCase() ?? s.id

/** Os servidores oficiais juntos pelo endereço, na ordem da distribuição. */
export function serverGroups(servers: ServerInfo[]): ServerInfo[][] {
  const groups = new Map<string, ServerInfo[]>()
  for (const s of servers) {
    if (s.kind !== 'official') continue
    const key = groupKey(s)
    groups.set(key, [...(groups.get(key) ?? []), s])
  }
  return [...groups.values()]
}

/** O grupo do servidor; um modpack do jogador é um grupo de um. */
export function groupOf(server: ServerInfo, servers: ServerInfo[]): ServerInfo[] {
  return serverGroups(servers).find((g) => g.some((s) => s.id === server.id)) ?? [server]
}

/** O começo que os nomes têm em comum ("OblyviumVulkan" e "Oblyvium - Versão Leve" → "Oblyvium"); sem ele, o nome do principal. */
export function groupName(group: ServerInfo[]): string {
  const main = (group.find((s) => s.main) ?? group[0]).name
  if (group.length === 1) return main
  let n = 0
  while (n < main.length && group.every((s) => s.name[n] === main[n])) n++
  const common = main.slice(0, n).replace(/[\s\-–—·|:([]+$/, '')
  return common.length >= 3 ? common : main
}

/** "Vulkan" ou "Leve"; com duas versões do mesmo tipo, o nome de cada pacote. */
export function variantName(server: ServerInfo, group: ServerInfo[]): string {
  if (group.filter((s) => s.group === server.group).length > 1) return server.name
  return server.group === 'OpenGL' && server.id.toLowerCase().includes('leve') ? t('Leve') : server.group
}

/** A versão que o clique no servidor abre: a selecionada, a última escolhida ou a principal. */
export function activeVariant(group: ServerInfo[], serverId: string | null, variants: Record<string, string>): ServerInfo {
  const last = variants[groupKey(group[0])]
  return group.find((s) => s.id === serverId) ?? group.find((s) => s.id === last) ?? group.find((s) => s.main) ?? group[0]
}

export type LiveState = { tone: 'success' | 'warning' | 'danger'; text: string }

/** O horário da volta, com o dia quando não é hoje. */
function backAt(ms: number, now: Date) {
  const at = new Date(ms)
  const time = at.toLocaleTimeString(locale(), { hour: '2-digit', minute: '2-digit' })
  return at.toDateString() === now.toDateString() ? time : `${at.toLocaleDateString(locale(), { day: '2-digit', month: '2-digit' })} ${time}`
}

/**
 * O estado do servidor em uma frase. O site sabe de manutenção e reinício; o ping é respondido pelo proxy e traz os
 * jogadores. O nome público no site tem de ser igual ao do launcher; sem ele, vale só o ping.
 */
export function liveState(name: string, ping: { online: number; max: number } | null, site: SiteServer[], now: Date): LiveState {
  const s = site.find((x) => x.name.toLowerCase() === name.toLowerCase())
  if (s?.state === 'maintenance') {
    const text = s.message ? t('Em manutenção: {message}', { message: s.message }) : t('Em manutenção')
    return { tone: 'warning', text: s.expectedBackAt ? `${text} · ${t('volta prevista: {time}', { time: backAt(s.expectedBackAt, now) })}` : text }
  }
  if (s?.state === 'restarting') return { tone: 'warning', text: t('Reiniciando, volta em instantes') }
  if (s?.state === 'starting') return { tone: 'warning', text: t('Ligando…') }
  if (s?.state === 'offline') return { tone: 'danger', text: t('Fora do ar no momento') }
  if (!ping) return { tone: 'danger', text: t('Sem resposta do servidor agora.') }
  const players = t('{online} de {max} jogadores online', { online: ping.online, max: ping.max })
  return s?.unstable ? { tone: 'warning', text: `${players} · ${t('instável')}` } : { tone: 'success', text: players }
}
