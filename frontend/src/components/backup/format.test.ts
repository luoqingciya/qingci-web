import { describe, expect, it } from 'vitest'
import { formatBytes, formatTime } from './format'

describe('备份概览', () => {
  it('将旧 WebDAV 的无时区时间和升级快照的 UTC 时间按同一时刻显示', () => {
    const local = formatTime('2026-12-29T04:15:26')
    expect(local).toEqual(formatTime('2026-12-29T04:15:26Z'))
    expect(local).toEqual(formatTime('2026-12-29T12:15:26+08:00'))
    expect(formatTime(null)).toBe('从未')
    expect(formatTime('invalid')).toBe('invalid')
  })
  it('区分空备份与跨单位的归档大小', () => {
    expect(formatBytes(0)).toBe('0 B')
    expect(formatBytes(1024)).toBe('1.0 KB')
    expect(formatBytes(2 ** 21)).toBe('2.00 MB')
    expect(formatBytes(2 ** 30)).toBe('1.00 GB')
  })
})
