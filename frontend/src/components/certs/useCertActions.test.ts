import { effectScope } from 'vue'
import { describe, expect, it, vi } from 'vitest'
import { fetchProxyRules, fetchSslOverview, fetchSslRuntimeConfig, type SslOverview, type SslRuntimeConfig } from '../../api/ssl'
import { useCertificateData } from './useCertificateData'
import { useCertDialog, useRecordAction } from './useCertActions'

vi.mock('../../api/ssl', () => ({ fetchProxyRules: vi.fn(), fetchSslOverview: vi.fn(), fetchSslRuntimeConfig: vi.fn() }))
vi.mock('../../composables/useToast', () => ({ useToast: () => ({ success: vi.fn(), error: vi.fn() }) }))

function delayed<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>(done => { resolve = done })
  return { promise, resolve }
}

describe('证书请求并发与组件生命周期', () => {
  it('较慢的概览响应不会覆盖最近一次结果', async () => {
    const scope = effectScope()
    const page = scope.run(useCertificateData)!
    const first = delayed<SslOverview>()
    vi.mocked(fetchSslOverview)
      .mockReturnValueOnce(first.promise)
      .mockResolvedValueOnce({ cert_dir: 'new' } as SslOverview)
    const slow = page.load()
    expect(page.loading.value).toBe(true)
    await page.load()
    first.resolve({ cert_dir: 'old' } as SslOverview)
    await slow
    expect(page.overview.value?.cert_dir).toBe('new')
    expect(page.loading.value).toBe(false)
    scope.stop()
  })

  it('代理刷新和卸载都会中止未完成请求', async () => {
    const scope = effectScope()
    const page = scope.run(useCertificateData)!
    vi.mocked(fetchProxyRules).mockResolvedValue([])
    const first = page.loadProxyRules()
    const second = page.loadProxyRules()
    const signals = vi.mocked(fetchProxyRules).mock.calls.map(([signal]) => signal)
    expect(signals[0]?.aborted).toBe(true)
    expect(signals[1]?.aborted).toBe(false)
    scope.stop()
    expect(signals[1]?.aborted).toBe(true)
    await Promise.all([first, second])
  })

  it('刷新中止旧概览，复用运行配置请求，卸载后不再读取配置', async () => {
    const scope = effectScope()
    const page = scope.run(useCertificateData)!
    const config = delayed<SslRuntimeConfig>()
    vi.mocked(fetchSslRuntimeConfig).mockReturnValueOnce(config.promise)
    vi.mocked(fetchSslOverview).mockResolvedValue({ cert_dir: 'ignored' } as SslOverview)
    vi.mocked(fetchProxyRules).mockResolvedValue([])
    page.refresh()
    page.refresh()
    const requests = vi.mocked(fetchSslOverview).mock.calls.slice(-2)
    expect(requests[0][0]?.aborted).toBe(true)
    expect(requests[1][0]?.aborted).toBe(false)
    expect(fetchSslRuntimeConfig).toHaveBeenCalledOnce()
    scope.stop()
    expect(requests[1][0]?.aborted).toBe(true)
    expect(vi.mocked(fetchSslRuntimeConfig).mock.calls[0][0]?.aborted).toBe(true)
    config.resolve({} as SslRuntimeConfig)
    await config.promise
    expect(page.runtime.value).toBeNull()
    expect(page.overview.value).toBeNull()
    page.refresh()
    expect(fetchSslRuntimeConfig).toHaveBeenCalledOnce()
  })

  it('同一记录去重，不同记录独立执行，失败时仍刷新列表', async () => {
    const task = delayed<string>()
    const action = vi.fn().mockReturnValueOnce(task.promise).mockRejectedValueOnce(new Error('失败'))
    const reload = vi.fn().mockResolvedValue(undefined)
    const { run, pending } = useRecordAction(action, '失败', reload)
    const first = run({ id: 1 })
    await run({ id: 1 })
    await run({ id: 2 })
    expect(action).toHaveBeenCalledTimes(2)
    expect(reload).toHaveBeenCalledOnce()
    expect([...pending]).toEqual([1])
    task.resolve('成功')
    await first
    expect(reload).toHaveBeenCalledTimes(2)
    expect(pending.size).toBe(0)
  })

  it('弹窗关闭时清空草稿，旧提交成功不会关闭新弹窗', async () => {
    const task = delayed<string>()
    const reset = vi.fn()
    const saved = vi.fn()
    const dialog = useCertDialog(saved, reset)
    const close = vi.fn()
    dialog.modal.value = { close } as unknown as HTMLDialogElement
    const operation = dialog.save(() => task.promise, '出错')
    const duplicate = vi.fn()
    await dialog.save(duplicate, '出错')
    expect(duplicate).not.toHaveBeenCalled()
    dialog.onClose()
    expect(reset).toHaveBeenCalledOnce()
    const next = vi.fn()
    dialog.modal.value = { close: next } as unknown as HTMLDialogElement
    task.resolve('成功')
    await operation
    expect(next).not.toHaveBeenCalled()
    expect(saved).toHaveBeenCalledOnce()
    expect(dialog.saving.value).toBe(false)
  })
})
