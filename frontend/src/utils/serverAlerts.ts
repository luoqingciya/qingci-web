import type { ServerStatus } from '../api/system'

export interface ServerAlert {
  message: string
  path: '/certs' | '/server'
  level: 'danger' | 'warn'
}

export function lowDisk(disk: ServerStatus['disks'][number]) {
  return disk.usage_percent >= 92 || (disk.total_bytes >= 10 * 1024 ** 3 && disk.available_bytes < 5 * 1024 ** 3)
}

export function serverAlerts(status: ServerStatus): ServerAlert[] {
  const alerts: ServerAlert[] = []
  function add(message: string, path: ServerAlert['path'] = '/server', level: ServerAlert['level'] = 'danger') {
    alerts.push({ message, path, level })
  }
  const { ssl, database, gateway, cpu, memory, disks } = status
  if (database.status !== 'up') add('数据库连接异常')
  if (gateway.status !== 'up') add('网关离线')
  if (ssl.expired) add(ssl.expired + ' 张证书已过期', '/certs')
  if (ssl.failed) add(ssl.failed + ' 张证书签发失败', '/certs')
  if (cpu.usage_percent >= 90) add('CPU 使用率 ' + cpu.usage_percent.toFixed(1) + '%')
  if (memory.usage_percent >= 90) add('内存使用率 ' + memory.usage_percent.toFixed(1) + '%')
  for (const disk of disks) {
    if (disk.usage_percent >= 92) add('磁盘 ' + disk.mount_point + ' 使用率 ' + disk.usage_percent.toFixed(1) + '%')
    else if (lowDisk(disk)) add('磁盘 ' + disk.mount_point + ' 可用空间不足 5 GiB', '/server', 'warn')
  }
  if (ssl.expiring_soon) add(ssl.expiring_soon + ' 张证书即将到期', '/certs', 'warn')
  return alerts
}
