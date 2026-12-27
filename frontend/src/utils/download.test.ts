import { afterEach, describe, expect, it, vi } from 'vitest'

import { downloadAuthenticatedFile } from './download'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('downloadAuthenticatedFile', () => {
  it('允许带 Content-Disposition: attachment 的 JSON 附件下载', async () => {
    const click = vi.fn()
    const remove = vi.fn()
    const appendChild = vi.fn()
    const anchor = { href: '', download: '', click, remove }

    vi.stubGlobal('document', {
      createElement: vi.fn(() => anchor),
      body: { appendChild },
    })
    vi.stubGlobal('window', {
      setTimeout: vi.fn(),
    })
    vi.stubGlobal('URL', {
      createObjectURL: vi.fn(() => 'blob:mock'),
      revokeObjectURL: vi.fn(),
    })
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => ({
        ok: true,
        status: 200,
        headers: new Headers({
          'content-type': 'application/json; charset=utf-8',
          'content-disposition': "attachment; filename*=UTF-8''%E6%B5%8B%E8%AF%95.json",
        }),
        blob: async () => new Blob(['{"ok":true}'], { type: 'application/json' }),
      })),
    )

    await downloadAuthenticatedFile('/api/v1/exam/exams/1/export/json', 'fallback.json')

    expect(anchor.download).toBe('测试.json')
    expect(anchor.href).toBe('blob:mock')
    expect(appendChild).toHaveBeenCalledWith(anchor)
    expect(click).toHaveBeenCalledTimes(1)
    expect(remove).toHaveBeenCalledTimes(1)
  })

  it('未带 attachment 的 JSON 响应仍按错误信封抛出提示', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => ({
        ok: true,
        status: 200,
        headers: new Headers({
          'content-type': 'application/json; charset=utf-8',
        }),
        json: async () => ({ code: 20000, message: '未登录' }),
      })),
    )

    await expect(
      downloadAuthenticatedFile('/api/v1/exam/exams/1/export/xlsx', 'fallback.xlsx'),
    ).rejects.toThrow('未登录')
  })
})
