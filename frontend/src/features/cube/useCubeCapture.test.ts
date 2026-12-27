import { effectScope, type EffectScope } from 'vue'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { useCubeCapture } from './useCubeCapture'

let scope: EffectScope
let unmount: () => void
vi.mock('vue', async (importOriginal) => ({
  ...await importOriginal<typeof import('vue')>(),
  onMounted: (fn: () => void) => fn(),
  onBeforeUnmount: (fn: () => void) => { unmount = fn },
  // 单测只检查离屏快照的分配与释放，不挂载取景窗口。
  useTemplateRef: () => ({ value: null }),
}))

afterEach(() => {
  scope.stop()
  vi.unstubAllGlobals()
})

function setup() {
  scope = effectScope()
  const ctx = { drawImage: vi.fn(), clearRect: vi.fn() }
  const frame = { width: 0, height: 0, getContext: () => ctx }
  const createElement = vi.fn(() => frame)
  vi.stubGlobal('document', Object.assign(new EventTarget(), { createElement }))
  vi.stubGlobal('cancelAnimationFrame', vi.fn())
  const capture = scope.run(useCubeCapture)!
  function load(name: string) {
    const file = new File(['photo'], name, { type: 'image/jpeg' })
    return capture.loadPhoto({ target: { files: [file] } } as unknown as Event)
  }
  return { load, capture, ctx, frame, createElement }
}

function bitmap() { return { width: 4032, height: 3024, close: vi.fn() } }

describe('魔方取景资源管理', () => {
  it('换图时复用并清空快照，原图用完即关闭，重置时释放像素缓冲', async () => {
    const { load, capture, ctx, frame, createElement } = setup()
    const a = bitmap()
    const b = bitmap()
    vi.stubGlobal('createImageBitmap', vi.fn().mockResolvedValueOnce(a).mockResolvedValueOnce(b))
    await load('a.jpg')
    expect(a.close).toHaveBeenCalledOnce()
    expect(frame).toMatchObject({ width: 2048, height: 1536 })
    await load('b.jpg')
    expect(createElement).toHaveBeenCalledOnce()
    expect(ctx.clearRect).toHaveBeenCalledWith(0, 0, 2048, 1536)
    expect(ctx.drawImage).toHaveBeenLastCalledWith(b, 0, 0, 2048, 1536)
    expect(b.close).toHaveBeenCalledOnce()
    capture.resetFrame()
    expect(frame.width).toBe(0)
  })

  it('连续选图只解码首尾两张，丢弃过期结果并只绘制最后一张', async () => {
    const { load, ctx } = setup()
    const a = bitmap()
    const c = bitmap()
    const decode = vi.fn().mockResolvedValueOnce(a).mockResolvedValueOnce(c)
    vi.stubGlobal('createImageBitmap', decode)
    await Promise.all([load('a.jpg'), load('b.jpg'), load('c.jpg')])
    expect(decode.mock.calls.map(([file]) => file.name)).toEqual(['a.jpg', 'c.jpg'])
    expect(a.close).toHaveBeenCalledOnce()
    expect(c.close).toHaveBeenCalledOnce()
    expect(ctx.drawImage).toHaveBeenCalledOnce()
    expect(ctx.drawImage).toHaveBeenCalledWith(c, 0, 0, 2048, 1536)
  })

  it('关闭取景窗口后才解码完成的原图也要释放', async () => {
    const { load, createElement } = setup()
    const a = bitmap()
    vi.stubGlobal('createImageBitmap', vi.fn().mockResolvedValue(a))
    const loading = load('late.jpg')
    unmount()
    await loading
    expect(a.close).toHaveBeenCalledOnce()
    expect(createElement).not.toHaveBeenCalled()
  })

  it('兼容解码路径在读取失败时也释放本地照片地址', async () => {
    const { load, capture } = setup()
    const revokeObjectURL = vi.fn()
    vi.stubGlobal('URL', { createObjectURL: () => 'blob:photo', revokeObjectURL })
    vi.stubGlobal('createImageBitmap', vi.fn().mockRejectedValue(new Error()))
    vi.stubGlobal('Image', class {
      async decode() { throw new Error() }
      removeAttribute() {}
    })
    await load('broken.jpg')
    expect(capture.error.value).toContain('无法读取照片')
    expect(capture.busy.value).toBe('')
    expect(revokeObjectURL).toHaveBeenCalledWith('blob:photo')
  })
})
