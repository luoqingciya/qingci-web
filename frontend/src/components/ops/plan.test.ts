import { describe, expect, it } from 'vitest'
import { cadence, newer } from './plan'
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
