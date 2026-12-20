import { describe, expect, it } from 'vitest'

import { requestFailureMessage, toParams } from './client'

describe('toParams', () => {
  it('过滤 undefined、null 和空字符串，但保留 0 和 false', () => {
    expect(
      toParams({
        page: 1,
        status: 0,
        archived: false,
        keyword: '',
        category: undefined,
        tag: null,
        mood: '开心',
      }),
    ).toEqual({
      page: 1,
      status: 0,
      archived: false,
      mood: '开心',
    })
  })
})

describe('requestFailureMessage', () => {
  it.each([
    [502, '服务暂时不可用'],
    [504, '请求超时'],
    [413, '文件过大'],
    [429, '操作过于频繁'],
    [undefined, '检查网络'],
  ] as const)('用中文解释 %s 并提供恢复建议', (status, expected) => {
    expect(requestFailureMessage(status)).toContain(expected)
  })

  it('区分连接超时与离线', () => {
    expect(requestFailureMessage(undefined, 'ECONNABORTED')).toContain('超时')
  })
})
