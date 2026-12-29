import { describe, expect, it } from 'vitest'
import { cadence, jobState, newer } from './plan'
import type { BuiltinJob } from '../../api/system'

describe('deployment and schedule', () => {
  it('compares stable releases numerically', () => {
    expect(newer('v1.3.10', 'v1.3.9')).toBe(true)
    expect(newer('v1.3.10', 'v1.4.0')).toBe(false)
    expect(newer('v1.3.10', 'v1.3.10')).toBe(false)
    expect(newer('latest', 'v1.3.9')).toBe(false)
  })
  it('keeps midnight and manual WebDAV plans distinct', () => {
    const plan: BuiltinJob = { name: 'webdav', title: 'WebDAV', available: true, running: false, history: [], interval_minutes: 1440, preferred_hour: 0 }
    expect(cadence(plan)).toContain('北京时间 0 时段')
    expect(cadence({ ...plan, interval_minutes: 0 })).toBe('仅手动')
    expect(cadence({ ...plan, available: false })).toBe('未启用')
  })
})

describe('HTTP 任务状态', () => {
  const at = '2026-01-02T03:04:05Z'
  const pending = { last_status: 'pending', last_run_at: at, running: false } as const
  it('区分尚未执行、服务执行中和结果未知', () => {
    expect(jobState({ ...pending, last_run_at: null })).toEqual({ label: '尚未执行' })
    expect(jobState({ ...pending, running: true })).toEqual({ label: '运行中', running: true, at })
    expect(jobState(pending)).toEqual({
      label: '执行中断，结果未知，请核对后重试', at, uncertain: true, retry: true,
    })
  })
  it('仅明确失败时展示失败，提交期间禁止再次提交', () => {
    const failed = { ...pending, last_status: 'failed' } as const
    expect(jobState(failed)).toMatchObject({ success: false, retry: true, at })
    expect(jobState(failed, true)).toMatchObject({ running: true, label: '运行中' })
    expect(jobState({ ...pending, last_status: 'ok' })).toMatchObject({ success: true, at })
  })
  it('内置任务缺少历史记录不代表失败', () => {
    expect(jobState({ history: [], running: false })).toEqual({ label: '暂无记录' })
    expect(jobState({ history: [], running: true })).toMatchObject({ running: true })
  })
})
