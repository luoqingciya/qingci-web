import { beforeEach, describe, expect, it, vi } from 'vitest'

import { activeToasts, dismissToast, notifyAssetFailure, useToast } from './useToast'

const toast = useToast()

beforeEach(() => {
  for (const item of activeToasts.value) dismissToast(item.id)
})

describe('Toast 队列裁剪', () => {
  it('多份资源失效只提示一次，不丢弃未提交的内容', () => {
    const reload = vi.fn()
    vi.stubGlobal('window', { location: { reload } })
    try {
      notifyAssetFailure()
      notifyAssetFailure()
      expect(activeToasts.value).toHaveLength(1)
      expect(reload).not.toHaveBeenCalled()
      activeToasts.value[0].action?.handler()
      expect(reload).toHaveBeenCalledTimes(1)
    } finally {
      vi.unstubAllGlobals()
    }
  })

  it('普通提示超过 3 条时挤掉最旧的', () => {
    for (const text of ['一', '二', '三', '四']) toast.success(text)

    expect(activeToasts.value.map((item) => item.message)).toEqual(['二', '三', '四'])
  })

  it('带「撤销」的提示不会被普通提示挤掉', () => {
    // 连删四条的场景：每条删除都挂着一个 6 秒后真正执行的撤销按钮
    toast.success('已删除 1', { action: { label: '撤销', handler: vi.fn() } })
    toast.success('已删除 2', { action: { label: '撤销', handler: vi.fn() } })
    toast.success('已删除 3', { action: { label: '撤销', handler: vi.fn() } })
    toast.success('已删除 4', { action: { label: '撤销', handler: vi.fn() } })

    const withUndo = activeToasts.value.filter((item) => item.action)
    expect(withUndo).toHaveLength(4)
  })

  it('溢出时优先挤掉纯告知类提示', () => {
    toast.success('纯提示 A')
    toast.success('已删除 1', { action: { label: '撤销', handler: vi.fn() } })
    toast.success('纯提示 B')
    toast.success('纯提示 C')
    toast.success('纯提示 D')

    const messages = activeToasts.value.map((item) => item.message)
    expect(messages).toContain('已删除 1')
    expect(messages).not.toContain('纯提示 A')
  })

  it('可撤销提示仍有硬上限，避免刷屏', () => {
    for (let index = 1; index <= 9; index += 1) {
      toast.success(`已删除 ${index}`, { action: { label: '撤销', handler: vi.fn() } })
    }

    expect(activeToasts.value.length).toBeLessThanOrEqual(6)
    // 保留的是最近的几条
    expect(activeToasts.value.at(-1)?.message).toBe('已删除 9')
  })
})
