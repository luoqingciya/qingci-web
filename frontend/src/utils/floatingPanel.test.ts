import { afterEach, describe, expect, it, vi } from 'vitest'

import { positionFloatingPanel } from './floatingPanel'

function createPanel() {
  const style = {} as CSSStyleDeclaration
  return {
    isConnected: true,
    style,
    matches: () => false,
    showPopover: vi.fn(),
    scrollHeight: 460,
    get offsetHeight() {
      return Math.min(462, parseFloat(style.maxHeight))
    },
  } as unknown as HTMLElement
}

describe('positionFloatingPanel', () => {
  afterEach(() => vi.unstubAllGlobals())

  it.each([
    [375, '23px', '340px'],
    [320, '12px', '296px'],
  ])('在 %i 像素宽的手机上保留两侧安全间距', (innerWidth, left, width) => {
    vi.stubGlobal('window', { innerWidth, innerHeight: 812 })
    const panel = createPanel()
    const anchor = { left: 40, top: 218, bottom: 260 } as DOMRect
    expect(positionFloatingPanel(panel, anchor, 340, 500)).toBe(true)
    expect(panel.style).toMatchObject({ left, width, top: '266px' })
  })

  it('横屏时向空间更大的一侧展开并限制高度', () => {
    vi.stubGlobal('window', { innerWidth: 844, innerHeight: 390 })
    const panel = createPanel()
    const anchor = { left: 180, top: 220, bottom: 262 } as DOMRect
    positionFloatingPanel(panel, anchor, 340, 500)
    expect(panel.style).toMatchObject({ top: '12px', maxHeight: '202px' })
  })

  it('浏览器不支持弹出层时沿用普通布局', () => {
    expect(positionFloatingPanel({} as HTMLElement, {} as DOMRect, 340, 500)).toBe(false)
  })
})
