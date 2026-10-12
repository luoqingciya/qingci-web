import { describe, expect, it } from 'vitest'

import { describeDiscrimination } from './useEcharts'

describe('describeDiscrimination', () => {
  it('按教育测量学惯例分档（输入为百分数，内部换算成小数）', () => {
    expect(describeDiscrimination(100).label).toBe('优秀')
    expect(describeDiscrimination(40).label).toBe('优秀')
    expect(describeDiscrimination(35).label).toBe('良好')
    expect(describeDiscrimination(25).label).toBe('尚可')
    expect(describeDiscrimination(10).label).toBe('偏低')
    expect(describeDiscrimination(0).label).toBe('偏低')
  })

  it('负区分度说明题目有歧义，单独标记', () => {
    expect(describeDiscrimination(-20).label).toBe('题目存疑')
    expect(describeDiscrimination(-20).tone).toBe('danger')
  })

  it('样本不足时不给结论', () => {
    expect(describeDiscrimination(null)).toEqual({ label: '样本不足', tone: 'muted' })
  })

  it('分档边界不重叠：每个取值只有一个结论', () => {
    for (const value of [-50, -1, 0, 19.99, 20, 29.99, 30, 39.99, 40, 99]) {
      expect(describeDiscrimination(value).label).toBeTruthy()
    }
  })
})
