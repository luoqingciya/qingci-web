import type { BuiltinJob, ScheduledHttpJob } from '../../api/system'

// Stable releases use vX.Y.Z. Compare all three numbers including skipped patch releases.
export function newer(version: string, current: string): boolean {
  const stable = /^v\d+\.\d+\.\d+$/
  if (!stable.test(version) || !stable.test(current)) return false
  const old = current.slice(1).split('.').map(Number)
  for (const [i, value] of version.slice(1).split('.').map(Number).entries()) {
    if (value !== old[i]) return value > old[i]!
  }
  return false
}

export function cadence(job: BuiltinJob | ScheduledHttpJob): string {
  if ('enabled' in job) {
    if (!job.enabled) return '已暂停'
    if (job.schedule_type === 'daily') {
      return `每天 ${job.daily_hour}:${String(job.daily_minute).padStart(2, '0')} UTC`
    }
  } else if (!job.available) return '未启用'
  const n = job.interval_minutes
  if (!n) return '仅手动'
  const every = n % 60 ? `每 ${n} 分钟` : `每 ${n / 60} 小时`
  if ('preferred_hour' in job && job.preferred_hour != null) return `${every} · 北京时间 ${job.preferred_hour} 时段`
  return 'available' in job && job.name === 'git' ? `变更 ${n / 60} 小时后` : every
}
