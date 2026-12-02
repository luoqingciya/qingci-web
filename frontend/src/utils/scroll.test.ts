import { afterEach, describe, expect, it, vi } from 'vitest'

import { scrollToTop } from './scroll'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('scrollToTop', () => {
  it('默认采用 smooth 滚动', () => {
    const scrollTo = vi.fn()
    vi.stubGlobal('window', { scrollTo })
    vi.stubGlobal('matchMedia', () => ({ matches: false }))

    scrollToTop()

    expect(scrollTo).toHaveBeenCalledWith({ top: 0, behavior: 'smooth' })
  })

  it('开启减少动效偏好时降级为 auto 立即跳转', () => {
    const scrollTo = vi.fn()
    vi.stubGlobal('window', { scrollTo })
    vi.stubGlobal('matchMedia', () => ({ matches: true }))

    scrollToTop()

    expect(scrollTo).toHaveBeenCalledWith({ top: 0, behavior: 'auto' })
  })
})
