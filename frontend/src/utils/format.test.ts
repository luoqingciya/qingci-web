import { describe, expect, it } from 'vitest'

import { formatDate, formatDateTime, formatMonthDay, truncate } from './format'

describe('formatDate', () => {
  it('把 ISO 8601 时间转成本地日期', () => {
    // 只断言格式，避免用例依赖运行机器的时区
    expect(formatDate('2026-10-12T04:04:44Z')).toMatch(/^\d{4}-\d{2}-\d{2}$/)
  })

  it('空值返回空字符串', () => {
    expect(formatDate(null)).toBe('')
    expect(formatDate(undefined)).toBe('')
    expect(formatDate('')).toBe('')
  })

  it('非法时间返回空字符串', () => {
    expect(formatDate('not-a-date')).toBe('')
  })
})

describe('formatDateTime', () => {
  it('包含日期与时间两部分', () => {
    expect(formatDateTime('2026-10-12T04:04:44Z')).toMatch(
      /^\d{4}-\d{2}-\d{2} \d{2}:\d{2}$/,
    )
  })

  it('空值返回空字符串', () => {
    expect(formatDateTime(null)).toBe('')
  })
})

describe('formatMonthDay', () => {
  it('只保留月日，格式为 MM-DD', () => {
    expect(formatMonthDay('2026-10-12T04:04:44Z')).toMatch(/^\d{2}-\d{2}$/)
  })

  it('空值与非法时间都返回空字符串', () => {
    expect(formatMonthDay(null)).toBe('')
    expect(formatMonthDay('not-a-date')).toBe('')
  })
})

describe('truncate', () => {
  it('超长时截断并追加省略号', () => {
    expect(truncate('abcdef', 3)).toBe('abc…')
  })

  it('未超长时原样返回', () => {
    expect(truncate('abc', 3)).toBe('abc')
    expect(truncate('ab', 3)).toBe('ab')
  })
})
