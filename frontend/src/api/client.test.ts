import { describe, expect, it } from 'vitest'

import { toParams } from './client'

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
