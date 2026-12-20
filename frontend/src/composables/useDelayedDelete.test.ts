import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useDelayedDelete } from './useDelayedDelete'
import { activeToasts, dismissToast, pauseToast } from './useToast'

beforeEach(() => { vi.useFakeTimers() })
afterEach(() => {
  while (activeToasts.value.length) dismissToast(activeToasts.value[0].id)
  vi.useRealTimers()
})

describe('延时删除', () => {
  it('悬停和键盘焦点都离开后才继续，倒计时完毕后旧撤销按钮失效', async () => {
    const remove = vi.fn().mockResolvedValue(null)
    const hooks = { label: '删除', onUndo: vi.fn(), onFail: vi.fn(), onDone: vi.fn() }
    const { scheduleDelete, isPending } = useDelayedDelete(remove)
    scheduleDelete(1, hooks)
    scheduleDelete(1, hooks)
    expect(activeToasts.value).toHaveLength(1)
    const item = activeToasts.value[0]
    vi.advanceTimersByTime(4000)
    pauseToast(item.id, 'hover', true)
    pauseToast(item.id, 'focus', true)
    pauseToast(item.id, 'hover', false)
    vi.advanceTimersByTime(9000)
    pauseToast(item.id, 'focus', false)
    vi.advanceTimersByTime(1999)
    expect(isPending(1)).toBe(true)
    expect(remove).not.toHaveBeenCalled()
    await vi.advanceTimersByTimeAsync(1)
    expect(activeToasts.value).toHaveLength(0)
    item.action!.handler()
    expect(hooks.onUndo).not.toHaveBeenCalled()
    expect(remove).toHaveBeenCalledTimes(1)
    expect(hooks.onDone).toHaveBeenCalledOnce()
    expect(isPending(1)).toBe(false)
  })

  it('排队的第七个删除获得完整撤销窗口，重复点击只恢复一次', async () => {
    const remove = vi.fn().mockResolvedValue(null)
    const hooks = { label: '删除', onUndo: vi.fn(), onFail: vi.fn() }
    const { scheduleDelete, isPending } = useDelayedDelete(remove)
    for (let id = 1; id <= 7; id++) scheduleDelete(id, hooks)
    expect(activeToasts.value.length).toBe(6)
    await vi.advanceTimersByTimeAsync(11000)
    expect(remove).toHaveBeenCalledTimes(6)
    const item = activeToasts.value[0]
    dismissToast(item.id)
    item.action!.handler()
    item.action!.handler()
    await vi.advanceTimersByTimeAsync(6000)
    expect(remove).toHaveBeenCalledTimes(6)
    expect(hooks.onUndo).toHaveBeenCalledOnce()
    expect(isPending(7)).toBe(false)
  })

  it('删除请求期间保持隐藏，请求失败后恢复条目', async () => {
    const hooks = { label: '删除', onUndo: vi.fn(), onFail: vi.fn() }
    const { scheduleDelete, isPending } = useDelayedDelete(async () => { throw new Error('failed') })
    scheduleDelete(3, hooks)
    vi.advanceTimersByTime(6000)
    expect(isPending(3)).toBe(true)
    await vi.advanceTimersByTimeAsync(0)
    expect(isPending(3)).toBe(false)
    expect(hooks.onFail).toHaveBeenCalledOnce()
  })
})
