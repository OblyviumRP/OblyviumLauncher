import { describe, expect, it } from 'vitest'
import type { ServerInfo, SiteServer } from '@/backend'
import { activeVariant, groupName, groupOf, liveState, serverGroups, variantName } from './server-groups'

const server = (o: Partial<ServerInfo>): ServerInfo => ({ id: 'x', name: 'X', description: '', mcVersion: '26.3', version: '1', loader: 'Fabric', icon: null, background: null, address: 'jogar.oblyvium.com.br', main: false, scene: 'arcane', packModCount: 0, group: 'OpenGL', kind: 'official', ...o })
const light = server({ id: 'oblyviumleve', name: 'Oblyvium - Versão Leve' })
const vulkan = server({ id: 'oblyviumvulkan', name: 'OblyviumVulkan', group: 'Vulkan', main: true })
const events = server({ id: 'eventos', name: 'Eventos', address: 'eventos.oblyvium.com.br' })
const pack = server({ id: 'pvp', name: 'PvP', address: null, kind: 'instance' })
const all = [light, vulkan, events, pack]

describe('server groups', () => {
  it('joins the versions of the same address under the shared name', () => {
    const groups = serverGroups(all)
    expect(groups.map(groupName)).toEqual(['Oblyvium', 'Eventos'])
    expect(groups[0].map((s) => variantName(s, groups[0]))).toEqual(['Leve', 'Vulkan'])
    expect(groupOf(pack, all)).toEqual([pack])
  })

  it('keeps servers without address apart and falls back to the main name', () => {
    expect(serverGroups([server({ id: 'a', address: null }), server({ id: 'b', address: null })])).toHaveLength(2)
    expect(groupName([server({ name: 'Leve' }), server({ name: 'Vulkan', main: true })])).toBe('Vulkan')
  })

  it('opens the selected version, then the last one picked, then the main one', () => {
    const group = [light, vulkan]
    expect(activeVariant(group, light.id, {})).toBe(light)
    expect(activeVariant(group, 'pvp', { 'jogar.oblyvium.com.br': light.id })).toBe(light)
    expect(activeVariant(group, 'pvp', { 'jogar.oblyvium.com.br': 'apagado' })).toBe(vulkan)
  })
})

describe('liveState', () => {
  const now = new Date(2026, 11, 21, 12, 0)
  const site = (o: Partial<SiteServer>): SiteServer[] => [{ name: 'oblyvium', state: 'online', unstable: false, message: null, expectedBackAt: null, ...o }]
  const ping = { online: 87, max: 200 }

  it('shows maintenance with the return time even when the proxy still answers', () => {
    const s = liveState('Oblyvium', ping, site({ state: 'maintenance', message: "mapa novo", expectedBackAt: new Date(2026, 11, 21, 15, 0).getTime() }), now)
    expect(s.tone).toBe('warning')
    expect(s.text).toContain('mapa novo')
    expect(s.text).toContain('15:00')
  })

  it('uses only the ping when the server is not published on the site', () => {
    expect(liveState('Oblyvium', ping, site({ name: 'Arena', state: 'offline' }), now).tone).toBe('success')
    expect(liveState('Oblyvium', null, [], now).tone).toBe('danger')
    expect(liveState('Oblyvium', ping, site({ unstable: true }), now).tone).toBe('warning')
  })
})
