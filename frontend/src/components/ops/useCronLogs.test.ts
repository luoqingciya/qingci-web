import { effectScope, nextTick, shallowRef } from 'vue'
import { expect, it, vi } from 'vitest'
import { fetchCronLogs, type CronLog } from '../../api/platform'
import { useCronLogs } from './useCronLogs'

vi.mock('../../api/platform', () => ({ fetchCronLogs: vi.fn() }))

it('任务状态变化时刷新日志，丢弃过期响应并在关闭时取消请求', async () => {
  const running = { id: 7, last_run_at: '2026-01-02T03:04:05Z', last_status: 'pending', running: true } as const
  const selected = shallowRef<ReturnType<Parameters<typeof useCronLogs>[0]>>()
  const scope = effectScope()
  const viewer = scope.run(() => useCronLogs(() => selected.value))!
  const request = vi.mocked(fetchCronLogs)
  let resolveFirst!: (logs: CronLog[]) => void
  request.mockImplementationOnce(() => new Promise(resolve => { resolveFirst = resolve }))
    .mockResolvedValueOnce([]).mockImplementationOnce(() => new Promise(() => {}))
  try {
    selected.value = running
    await nextTick()
    selected.value = { ...running }
    await nextTick()
    expect(request).toHaveBeenCalledTimes(1)
    selected.value = { ...running, last_status: 'ok', running: false }
    await nextTick()
    expect(request.mock.calls[0]![1]?.aborted).toBe(true)
    expect(request).toHaveBeenCalledTimes(2)
    resolveFirst([{ id: 1 } as CronLog])
    await nextTick()
    expect(viewer.logs.value).toEqual([])
    viewer.reload()
    await nextTick()
    expect(viewer.loading.value).toBe(true)
    selected.value = undefined
    await nextTick()
    expect(request.mock.calls[2]![1]?.aborted).toBe(true)
    expect(viewer.loading.value).toBe(false)
  } finally {
    scope.stop()
  }
})
