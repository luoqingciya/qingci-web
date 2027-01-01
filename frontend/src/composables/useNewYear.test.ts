import { describe, expect, it } from 'vitest'
import { countdown, festivalDate, NEW_YEAR } from './useNewYear'

describe('2027 春节倒计时', () => {
  it('元旦之后仍在倒数，首页显示完整的天、时、分、秒', () => {
    const january = countdown(Date.parse('2027-01-01T00:00:00+08:00'))
    expect(january.showOnHome).toBe(true)
    expect(january.compact).toBe('36天 00:00:00')
    expect(january.parts.map(part => part.digits)).toEqual(['36', '00', '00', '00'])
    expect(countdown(Date.parse('2027-01-02T00:00:00+08:00')).showOnHome).toBe(true)
  })

  it('全球访客都以北京时间零点为准，天数归零时只显示时分秒', () => {
    expect(NEW_YEAR).toBe(Date.UTC(2027, 1, 5, 16))
    expect(festivalDate).toBe('2月6日')
    expect(countdown(Date.parse('2027-02-04T16:00:00Z')).compact).toBe('1天 00:00:00')
    const lastDay = countdown(Date.parse('2027-02-05T00:00:01+08:00'))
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

  it('正月初一保留首页祝福，初二零点收起入口，独立页仍停在祝福', () => {
    expect(countdown(Date.parse('2027-02-06T15:59:59.999Z')).showOnHome).toBe(true)
    expect(countdown(Date.parse('2027-02-06T16:00:00Z'))).toMatchObject({ showOnHome: false, seconds: 0 })
  })
})
