import { describe, expect, it } from 'vitest'

import { calendarDay, homeWidgets } from './homeWidgets'

describe('首页挂件', () => {
  it('区分旧配置和主动关闭所有挂件', () => {
    expect(homeWidgets()).toEqual(['clock', 'quote', 'random'])
    expect(homeWidgets([])).toEqual([])
  })

  it('只在有公开文章时提供随机文章入口，不改变已保存的设置', () => {
    expect(homeWidgets(['random'], false)).toEqual([])
    expect(homeWidgets(['random', 'quote', 'clock'], false)).toEqual(['clock', 'quote'])
    expect(homeWidgets(['random', 'clock'], true)).toEqual(['clock', 'random'])
  })

  it('每日一言按本地午夜更新', () => {
    const day = calendarDay(new Date(2026, 11, 31, 0, 0))
    expect(calendarDay(new Date(2026, 11, 31, 23, 59))).toBe(day)
    expect(calendarDay(new Date(2027, 0, 1, 0, 0))).toBe(day + 1)
  })
})
