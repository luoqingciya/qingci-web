import { describe, expect, it } from 'vitest'
import type { ServerStatus } from '../api/system'
import { serverAlerts } from './serverAlerts'

function healthy() {
  return {
    database: { status: 'up' }, gateway: { status: 'up' },
    ssl: { expired: 0, expiring_soon: 0, failed: 0 },
    cpu: { usage_percent: 89 }, memory: { usage_percent: 89 },
    disks: [{ mount_point: '/', usage_percent: 91 }],
  } as ServerStatus
}

describe('仪表盘异常提醒', () => {
  it('正常状态下不占用提醒区域', () => {
    expect(serverAlerts(healthy())).toEqual([])
  })

  it('同时列出证书的过期、签发失败和即将到期提醒', () => {
    const status = healthy()
    Object.assign(status.ssl, { expired: 2, failed: 1, expiring_soon: 3 })
    const alerts = serverAlerts(status)
    expect(alerts.map(item => item.level)).toEqual(['danger', 'danger', 'warn'])
    expect(alerts.every(item => item.path === '/certs')).toBe(true)
  })

  it('按仪表盘危险阈值提示资源和连接异常，并检查非根分区', () => {
    const status = healthy()
    status.cpu.usage_percent = status.memory.usage_percent = 90
    status.disks.push({ ...status.disks[0], mount_point: '/data', usage_percent: 92 })
    status.database.status = 'down'
    status.gateway.status = 'offline'
    const alerts = serverAlerts(status)
    expect(alerts).toHaveLength(5)
    expect(alerts.every(item => item.path === '/server')).toBe(true)
    expect(alerts.some(item => item.message.includes('/data'))).toBe(true)
  })
})

it('空间不足时提示大容量分区，跳过小型系统挂载', () => {
  const status = healthy()
  Object.assign(status.disks[0], { total_bytes: 24 * 1024 ** 3, available_bytes: 4 * 1024 ** 3 })
  expect(serverAlerts(status)[0].level).toBe('warn')
  status.disks[0].total_bytes = 8 * 1024 ** 3
  expect(serverAlerts(status)).toEqual([])
})
