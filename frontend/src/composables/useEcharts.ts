/**
 * ECharts 轻封装（规划书 11.13 指定 ECharts）。
 *
 * 只注册用到的图表与组件：全量 `import * as echarts from 'echarts'` 会把整个
 * 图形库塞进产物（1MB+），项目只注册柱状图、折线图和雷达图。
 *
 * 主题色在 `CHART_THEME` 里集中定义，避免两个页面各写一套颜色导致风格漂移。
 */
import { onBeforeUnmount, onMounted, watch, type Ref } from 'vue'

import { BarChart, LineChart, RadarChart } from 'echarts/charts'
import { GridComponent, TooltipComponent } from 'echarts/components'
import * as echarts from 'echarts/core'
import { CanvasRenderer } from 'echarts/renderers'
import type { EChartsCoreOption } from 'echarts/core'

// 只注册实际用到的图表与组件：多注册一个就是一个白付的体积。
// 浏览趋势与考试报表复用同一份注册和主题。
echarts.use([BarChart, LineChart, RadarChart, GridComponent, TooltipComponent, CanvasRenderer])

export type ChartOption = EChartsCoreOption

/**
 * 图表配色。
 *
 * **必须是字面色**：canvas 里读不到 CSS 变量。
 * 因此这里的值要与 `styles/global.css` 的 `:root` 手工保持一致——
 * 改主题时两处都要改（后台自定义主色只影响 DOM，不影响图表，
 * 这是可接受的取舍：图表数量少，且主色改动不频繁）。
 */
export const CHART_THEME = {
  text: '#ece5d8',
  muted: '#a49c8e',
  accent: '#d3bc8e',
  accentSecondary: '#f4ead0',
  ok: '#9ed3a6',
  warn: '#e3c07f',
  danger: '#dd7f86',
  border: 'rgba(211, 188, 142, 0.2)',
  surface: '#0f1117',
} as const

export interface ChartThemeColors {
  text: string
  muted: string
  accent: string
  accentSecondary: string
  accentArea: string
  ok: string
  warn: string
  danger: string
  border: string
  surface: string
}

function hexToRgba(hex: string, alpha: number): string | null {
  const clean = hex.trim().replace(/^#/, '')
  const normalized =
    clean.length === 3
      ? clean
          .split('')
          .map((ch) => ch + ch)
          .join('')
      : clean
  if (!/^[0-9a-fA-F]{6}$/.test(normalized)) return null
  const r = Number.parseInt(normalized.slice(0, 2), 16)
  const g = Number.parseInt(normalized.slice(2, 4), 16)
  const b = Number.parseInt(normalized.slice(4, 6), 16)
  return `rgba(${r}, ${g}, ${b}, ${alpha})`
}

/**
 * 运行时从 `:root` 读取当前生效的 CSS 主题变量，让 ECharts 图表随管理员自定义主色联动。
 * 在 SSR 或无样式的单元测试环境里安全回落到 `CHART_THEME`。
 */
export function readChartTheme(): ChartThemeColors {
  const fallback: ChartThemeColors = {
    ...CHART_THEME,
    accentArea: 'rgba(211, 188, 142, 0.2)',
  }
  if (typeof document === 'undefined' || typeof getComputedStyle !== 'function') {
    return fallback
  }
  const styles = getComputedStyle(document.documentElement)
  const pick = (name: string, defaultVal: string): string =>
    styles.getPropertyValue(name).trim() || defaultVal

  const accent = pick('--color-accent', fallback.accent)
  return {
    text: pick('--color-text', fallback.text),
    muted: pick('--color-text-muted', fallback.muted),
    accent,
    accentSecondary: pick('--color-accent-2', fallback.accentSecondary),
    accentArea: hexToRgba(accent, 0.2) ?? fallback.accentArea,
    ok: pick('--color-ok', fallback.ok),
    warn: pick('--color-warn', fallback.warn),
    danger: pick('--color-danger', fallback.danger),
    border: pick('--color-border', fallback.border),
    surface: pick('--color-input', fallback.surface),
  }
}

/** 分数段配色：由低到高从红过渡到绿（语义色，不参与主色相）。 */
export const BAND_COLORS = ['#dd7f86', '#e3a87f', '#e3c07f', '#c4c48a', '#9ed3a6'] as const

/** 区分度阈值（教育测量学的常用经验值）。 */
export const DISCRIMINATION_LEVELS = [
  { min: 0.4, label: '优秀', tone: 'ok' },
  { min: 0.3, label: '良好', tone: 'ok' },
  { min: 0.2, label: '尚可', tone: 'warn' },
  { min: 0, label: '偏低', tone: 'warn' },
] as const

/**
 * 区分度评价（教育测量学惯例，用小数口径）：
 * ≥0.4 优秀、0.3–0.4 良好、0.2–0.3 尚可、<0.2 偏低，负数说明题目有歧义。
 */
export function describeDiscrimination(value: number | null): {
  label: string
  tone: string
} {
  if (value === null) return { label: '样本不足', tone: 'muted' }
  const ratio = value / 100
  if (ratio < 0) return { label: '题目存疑', tone: 'danger' }
  for (const level of DISCRIMINATION_LEVELS) {
    if (ratio >= level.min) return { label: level.label, tone: level.tone }
  }
  return { label: '偏低', tone: 'warn' }
}

/** 挂载一个 ECharts 实例，随 option 变化更新，并跟随容器尺寸变化。 */
export function useChart(container: Ref<HTMLElement | null>, option: Ref<ChartOption>) {
  let instance: echarts.ECharts | null = null
  let observer: ResizeObserver | null = null

  function render(): void {
    if (!container.value) return
    if (instance && typeof instance.getDom === 'function' && instance.getDom() !== container.value) {
      instance.dispose()
      instance = null
    }
    if (!instance) {
      instance = echarts.init(container.value, undefined, { renderer: 'canvas' })
    }
    instance.setOption(option.value, true)
  }

  function bindObserver(element: HTMLElement): void {
    observer?.disconnect()
    observer = null
    if (typeof ResizeObserver === 'undefined') return
    observer = new ResizeObserver(() => instance?.resize())
    observer.observe(element)
  }

  onMounted(() => {
    render()
    if (container.value) bindObserver(container.value)
  })

  watch(option, render, { deep: true })
  // 容器常位于 v-if 分支里：加载完成前是 null，挂载时初始化不了，
  // 且重新加载时容器会被卸载再重建，需要在置空时释放旧实例。
  watch(container, (element) => {
    if (!element) {
      observer?.disconnect()
      observer = null
      instance?.dispose()
      instance = null
      return
    }
    render()
    bindObserver(element)
  })

  onBeforeUnmount(() => {
    observer?.disconnect()
    observer = null
    instance?.dispose()
    instance = null
  })

  return {
    /** 供「重新加载」后强制重绘（例如容器刚从 v-if 分支渲染出来）。 */
    refresh: render,
  }
}
