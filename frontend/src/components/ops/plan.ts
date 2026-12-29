import type { BuiltinJob, ScheduledHttpJob } from '../../api/system'

type JobProgress = Pick<ScheduledHttpJob, 'last_run_at' | 'last_status' | 'running'>
  | Pick<BuiltinJob, 'history' | 'running'>

export const verifyRetry = '上次执行已中断，结果未知。请先核对运行记录和目标服务，确认请求可以安全重发。'

/** pending 只标记持久化阶段，运行中还需要当前服务的执行标记。 */
export function jobState(job: JobProgress, submitting = false) {
  const at = 'history' in job ? job.history[0]?.at : job.last_run_at
  if (submitting || job.running) return { label: '运行中', at, running: true } as const
  if (!('history' in job) && job.last_status === 'pending') {
    if (!at) return { label: '尚未执行' } as const
    return { label: '执行中断，结果未知，请核对后重试', at, uncertain: true, retry: true } as const
  }
  const success = 'history' in job ? job.history[0]?.success : job.last_status === 'ok'
  if (success == null) return { label: '暂无记录' } as const
  return success ? { label: '执行成功', at, success: true } as const
    : { label: '上次失败', at, success: false, retry: true } as const
}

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
