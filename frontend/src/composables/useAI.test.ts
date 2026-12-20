import { describe, expect, it, vi } from 'vitest'

import { ApiError } from '../api/client'
import { describeAIError, useAI, resetAIStatus } from './useAI'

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

vi.mock('../api/workspace', () => ({ fetchAIStatus: vi.fn() }))

it.each([true, false])('AI 查询失败可重试，并发去重并缓存成功状态 %s', async (enabled) => {
  const { fetchAIStatus } = await import('../api/workspace')
  resetAIStatus()
  const request = vi.mocked(fetchAIStatus).mockReset()
  request.mockRejectedValueOnce(new Error('offline')).mockResolvedValueOnce({ enabled })
  const ai = useAI()
  await ai.ensureStatus()
  expect(ai.loaded.value).toBe(false)
  expect(ai.statusFailed.value).toBe(true)
  await Promise.all([ai.ensureStatus(), ai.ensureStatus()])
  await ai.ensureStatus()
  expect(request).toHaveBeenCalledTimes(2)
  expect(ai.enabled.value).toBe(enabled)
  expect(ai.loaded.value).toBe(true)
  expect(ai.statusFailed.value).toBe(false)
})
