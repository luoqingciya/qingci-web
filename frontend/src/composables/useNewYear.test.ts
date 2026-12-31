import { describe, expect, it } from 'vitest'
import { countdown, NEW_YEAR } from './useNewYear'

describe('2027 跨年倒计时', () => {
  it('全球访客都以北京时间零点为准，天数归零时只显示时分秒', () => {
    expect(NEW_YEAR).toBe(Date.UTC(2026, 11, 31, 16))
    expect(countdown(Date.parse('2026-12-30T15:59:59Z')).compact).toBe('1天 00:00:01')
    const lastDay = countdown(Date.parse('2026-12-31T00:00:01+08:00'))
    expect(lastDay.compact).toBe('23:59:59')
    expect(lastDay.parts.map(part => part.unit)).toEqual(['时', '分', '秒'])
  })

  it('在整秒边界向上取整，最后一秒不会提前显示祝福', () => {
    expect(countdown(NEW_YEAR - 10001).seconds).toBe(11)
    expect(countdown(NEW_YEAR - 10000).seconds).toBe(10)
    expect(countdown(NEW_YEAR - 1).compact).toBe('00:00:01')
    expect(countdown(NEW_YEAR).seconds).toBe(0)
    expect(countdown(NEW_YEAR + 500).compact).toBe('00:00:00')
  })

  it('元旦当天保留首页入口，次日自动隐藏', () => {
    expect(countdown(Date.parse('2027-01-01T15:59:59.999Z')).showOnHome).toBe(true)
    expect(countdown(Date.parse('2027-01-01T16:00:00Z')).showOnHome).toBe(false)
  })
})
