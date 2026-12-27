import { afterEach, describe, expect, it, vi } from 'vitest'
import { effectScope, nextTick, ref } from 'vue'
import { useVisiblePolling } from './useVisiblePolling'

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

describe('useVisiblePolling', () => {
  it('隐藏、暂停和卸载都释放定时器，重新可见只补采一次', async () => {
    vi.useFakeTimers()
    const doc = Object.assign(new EventTarget(), { hidden: false })
    vi.stubGlobal('document', doc)
    vi.stubGlobal('window', globalThis)
    const enabled = ref(true)
    const poll = vi.fn()
    const scope = effectScope()
    scope.run(() => useVisiblePolling(enabled, 5000, poll))
    expect(poll).toHaveBeenCalledTimes(1)
    vi.advanceTimersByTime(60000)
    expect(poll).toHaveBeenCalledTimes(13)

    doc.hidden = true
    doc.dispatchEvent(new Event('visibilitychange'))
    expect(vi.getTimerCount()).toBe(0)
    vi.advanceTimersByTime(60000)
    doc.hidden = false
    doc.dispatchEvent(new Event('visibilitychange'))
    expect(poll).toHaveBeenCalledTimes(14)
    enabled.value = false
    await nextTick()
    expect(vi.getTimerCount()).toBe(0)
    enabled.value = true
    await nextTick()
    expect(poll).toHaveBeenCalledTimes(15)
    scope.stop()
    doc.dispatchEvent(new Event('visibilitychange'))
    vi.advanceTimersByTime(60000)
    expect(vi.getTimerCount()).toBe(0)
    expect(poll).toHaveBeenCalledTimes(15)
  })
})
