import { afterEach, describe, expect, it, vi } from 'vitest'
import { effectScope, ref } from 'vue'
import { useCopyLink } from './useCopyLink'

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

function setup(writeText?: (value: string) => Promise<void>) {
  vi.useFakeTimers()
  vi.stubGlobal('navigator', writeText ? { clipboard: { writeText } } : {})
  const url = ref('https://www.example.org/p/abc')
  const scope = effectScope()
  return { scope, url, ...scope.run(() => useCopyLink(() => url.value))! }
}

describe('useCopyLink', () => {
  it('复制完整地址，短暂反馈，离开页面时释放定时器', async () => {
    const write = vi.fn(async () => {})
    const { copy, scope, state, url } = setup(write)
    await copy()
    expect(write).toHaveBeenCalledWith(url.value)
    expect(state.value).toBe('copied')
    vi.advanceTimersByTime(2000)
    expect(state.value).toBe('idle')
    await copy()
    scope.stop()
    expect(vi.getTimerCount()).toBe(0)
  })

  it.each([undefined, async () => { throw new Error('权限被拒绝') }])(
    '剪贴板不可用时可手动复制，无需回显到通知中',
    async write => {
      const { copy, scope, state, reset } = setup(write)
      await copy()
      expect(state.value).toBe('manual')
      reset()
      expect(state.value).toBe('idle')
      scope.stop()
    },
  )

  it('令牌轮换时丢弃旧地址的异步复制结果', async () => {
    let resolve!: () => void
    const { copy, scope, state, url } = setup(() => new Promise<void>(done => { resolve = done }))
    const pending = copy()
    expect(state.value).toBe('copying')
    url.value = 'https://www.example.org/p/new'
    resolve()
    await pending
    expect(state.value).toBe('idle')
    expect(vi.getTimerCount()).toBe(0)
    scope.stop()
  })
})
