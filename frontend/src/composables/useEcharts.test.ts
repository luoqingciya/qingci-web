import { effectScope, nextTick, ref } from 'vue'
import { afterEach, describe, expect, it, vi } from 'vitest'

vi.mock('./chartRenderer', () => ({
  init: vi.fn(() => ({
    setOption: vi.fn(),
    resize: vi.fn(),
    dispose: vi.fn(),
  })),
}))

import { init } from './chartRenderer'
import { CHART_THEME, readChartTheme, useChart } from './useEcharts'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.clearAllMocks()
})

describe('useChart', () => {
  it('容器在 v-if 中延后挂载时也会初始化 ResizeObserver', async () => {
    const observe = vi.fn()
    const disconnect = vi.fn()
    vi.stubGlobal(
      'ResizeObserver',
      class {
        observe = observe
        disconnect = disconnect
      },
    )

    const container = ref<HTMLElement | null>(null)
    const option = ref({ series: [] })
    const scope = effectScope()

    scope.run(() => {
      useChart(container, option)
    })

    // 挂载时容器尚未渲染（v-if 为假），不能注册监听
    expect(observe).not.toHaveBeenCalled()

    const fakeEl = {} as HTMLElement
    container.value = fakeEl
    await nextTick()
    await vi.dynamicImportSettled()

    expect(observe).toHaveBeenCalledTimes(1)
    expect(observe).toHaveBeenCalledWith(fakeEl)
    scope.stop()
  })

  it('容器在重新计算卸载后重新挂载时会释放旧实例并重绘', async () => {
    const observe = vi.fn()
    const disconnect = vi.fn()
    vi.stubGlobal(
      'ResizeObserver',
      class {
        observe = observe
        disconnect = disconnect
      },
    )

    const el1 = { id: 1 } as unknown as HTMLElement
    const el2 = { id: 2 } as unknown as HTMLElement
    const container = ref<HTMLElement | null>(el1)
    const option = ref({ series: [] })
    const scope = effectScope()

    scope.run(() => {
      useChart(container, option)
    })

    await vi.dynamicImportSettled()
    expect(init).toHaveBeenCalledTimes(1)
    expect(init).toHaveBeenLastCalledWith(el1, undefined, { renderer: 'canvas' })
    const firstInstance = vi.mocked(init).mock.results[0].value

    container.value = null
    await nextTick()
    expect(firstInstance.dispose).toHaveBeenCalledTimes(1)
    expect(disconnect).toHaveBeenCalled()

    container.value = el2
    await nextTick()
    await vi.dynamicImportSettled()
    expect(init).toHaveBeenCalledTimes(2)
    expect(init).toHaveBeenLastCalledWith(el2, undefined, { renderer: 'canvas' })
    expect(observe).toHaveBeenLastCalledWith(el2)
    scope.stop()
  })

  it('接近视口才初始化，卸载后不再响应迟到的通知', async () => {
    let notify!: (entries: Array<{ isIntersecting: boolean }>) => void
    vi.stubGlobal('IntersectionObserver', class {
      constructor(callback: typeof notify) { notify = callback }
      observe = vi.fn()
      disconnect = vi.fn()
    })
    const option = ref({ series: [{ data: [1] }] })
    const container = ref<HTMLElement | null>({} as HTMLElement)
    const scope = effectScope()
    scope.run(() => useChart(container, option))
    notify([{ isIntersecting: false }])
    option.value.series[0].data = [2]
    await vi.dynamicImportSettled()
    expect(init).not.toHaveBeenCalled()
    notify([{ isIntersecting: true }])
    await vi.dynamicImportSettled()
    const instance = vi.mocked(init).mock.results[0].value
    expect(instance.setOption).toHaveBeenCalledWith({ series: [{ data: [2] }] }, true)
    scope.stop()
    expect(instance.dispose).toHaveBeenCalledTimes(1)
    notify([{ isIntersecting: true }])
    await vi.dynamicImportSettled()
    expect(init).toHaveBeenCalledTimes(1)
  })
})

describe('readChartTheme', () => {
  it('无 DOM 环境时回落到默认 CHART_THEME', () => {
    const theme = readChartTheme()
    expect(theme.accent).toBe(CHART_THEME.accent)
    expect(theme.muted).toBe(CHART_THEME.muted)
    expect(theme.accentArea).toBe('rgba(211, 188, 142, 0.2)')
  })

  it('读取自定义 CSS 主色变量并推导 accentArea', () => {
    const vars: Record<string, string> = {
      '--color-accent': '#4a7',
      '--color-text': '#ffffff',
      '--color-border': 'rgba(68, 170, 119, 0.3)',
    }
    vi.stubGlobal('document', { documentElement: {} })
    vi.stubGlobal('getComputedStyle', () => ({
      getPropertyValue: (name: string) => vars[name] ?? '',
    }))

    const theme = readChartTheme()
    expect(theme.accent).toBe('#4a7')
    expect(theme.accentArea).toBe('rgba(68, 170, 119, 0.2)')
    expect(theme.text).toBe('#ffffff')
    expect(theme.border).toBe('rgba(68, 170, 119, 0.3)')
    expect(theme.ok).toBe(CHART_THEME.ok)
  })
})
