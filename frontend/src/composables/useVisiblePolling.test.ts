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

function setup(enabled = true, hidden = false) {
  vi.useFakeTimers()
  const doc = Object.assign(new EventTarget(), { hidden })
  vi.stubGlobal('document', doc)
  vi.stubGlobal('window', globalThis)
  const visible = (show: boolean) => {
    doc.hidden = !show
    doc.dispatchEvent(new Event('visibilitychange'))
  }
  const active = ref(enabled)
  const scope = effectScope()
  const calls: { signal: AbortSignal; reason: string; finish: () => void }[] = []
  const controls = scope.run(() => useVisiblePolling(active, 1000, (signal, reason) =>
    new Promise<void>(finish => calls.push({ signal, reason, finish })),
  ))!
  return { scope, visible, calls, active, ...controls }
}

describe('可见性轮询并发控制', () => {
  it('慢请求跨过的周期和连续手动刷新不堆积', async () => {
    const { scope, pending, calls, refresh } = setup()
    vi.advanceTimersByTime(12_000)
    refresh()
    expect(calls).toHaveLength(1)
    expect(pending.value).toBe(true)
    calls[0].finish()
    await nextTick()
    expect(pending.value).toBe(false)
    vi.advanceTimersByTime(1000)
    expect(calls.map(c => c.reason)).toEqual(['resume', 'tick'])
    scope.stop()
  })

  it('隐藏后使响应失效，快速切回时旧请求结束后只补一次', async () => {
    const { scope, visible, calls } = setup()
    visible(false)
    expect(calls[0].signal.aborted).toBe(true)
    expect(vi.getTimerCount()).toBe(0)
    visible(true)
    visible(true)
    vi.advanceTimersByTime(5000)
    expect(calls).toHaveLength(1)
    calls[0].finish()
    await nextTick()
    expect(calls.map(c => c.reason)).toEqual(['resume', 'resume'])
    scope.stop()
  })

  it('关闭自动刷新仍能手动查询，日志源切换只取最后一次', async () => {
    const { scope, visible, calls, restart, refresh } = setup(false, true)
    refresh()
    expect(calls).toHaveLength(0)
    visible(true)
    expect(calls[0].reason).toBe('manual')
    restart()
    restart()
    expect(calls[0].signal.aborted).toBe(true)
    calls[0].finish()
    await nextTick()
    expect(calls).toHaveLength(2)
    calls[1].finish()
    await nextTick()
    visible(false)
    visible(true)
    vi.advanceTimersByTime(10000)
    expect(calls).toHaveLength(2)
    expect(vi.getTimerCount()).toBe(0)
    scope.stop()
  })

  it('暂停与卸载阻断在途结果，页面销毁后不再补采', async () => {
    const { scope, active, calls, lifetime, restart, refresh } = setup()
    active.value = false
    expect(calls[0].signal.aborted).toBe(true)
    active.value = true
    restart()
    scope.stop()
    expect(lifetime.aborted).toBe(true)
    calls[0].finish()
    await nextTick()
    refresh()
    expect(calls).toHaveLength(1)
    expect(vi.getTimerCount()).toBe(0)
  })
})
