import { describe, expect, it } from 'vitest'

import { ApiError } from '../api/client'
import { describeAIError } from './useAI'

describe('describeAIError', () => {
  it('未启用时给出「去哪里打开」的可执行提示', () => {
    const message = describeAIError(new ApiError('AI 功能未启用', 32003))

    expect(message).toContain('未启用')
    expect(message).toContain('AI_ENABLED')
  })

  it('上游失败时保留原始信息，便于定位', () => {
    const message = describeAIError(new ApiError('连接超时', 32004))

    expect(message).toContain('连接超时')
    expect(message).toContain('AI 服务调用失败')
  })

  it('其他业务码原样透出', () => {
    expect(describeAIError(new ApiError('参数不对', 10001))).toBe('参数不对')
  })

  it('非 ApiError 也能给出可读文案', () => {
    expect(describeAIError(new Error('boom'))).toBe('boom')
    expect(describeAIError('weird')).toBe('AI 调用失败')
    expect(describeAIError(null)).toBe('AI 调用失败')
  })
})
