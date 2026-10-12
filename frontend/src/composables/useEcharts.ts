/**
 * ECharts 轻封装（规划书 11.13 指定 ECharts）。
 *
 * 只注册用到的图表与组件：全量 `import * as echarts from 'echarts'` 会把整个
 * 图形库塞进产物（1MB+），而统计页只需要柱状图、饼图与雷达图。
 *
 * 主题色在 `CHART_THEME` 里集中定义，避免两个页面各写一套颜色导致风格漂移。
 */
import { onBeforeUnmount, onMounted, watch, type Ref } from 'vue'

import { BarChart, RadarChart } from 'echarts/charts'
import { GridComponent, TooltipComponent } from 'echarts/components'
import * as echarts from 'echarts/core'
import { CanvasRenderer } from 'echarts/renderers'
import type { EChartsCoreOption } from 'echarts/core'

// 只注册实际用到的图表与组件：多注册一个就是一个白付的体积。
// 当前用到：柱状图（分数段、知识点）、雷达图（单考生知识点）；无饼图、无图例。
echarts.use([BarChart, RadarChart, GridComponent, TooltipComponent, CanvasRenderer])

export type ChartOption = EChartsCoreOption

/** 与 `styles/global.css` 的暗色变量保持一致。 */
export const CHART_THEME = {
  text: '#e8eaed',
  muted: '#9aa0a6',
  accent: '#7aa2f7',
  ok: '#9ece6a',
  warn: '#e0af68',
  danger: '#f7768e',
  border: 'rgba(255, 255, 255, 0.12)',
  surface: '#14171c',
} as const

/** 分数段配色：由低到高从红过渡到绿。 */
export const BAND_COLORS = ['#f7768e', '#e0af68', '#7aa2f7', '#9ece6a', '#73daca'] as const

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
    if (!instance) {
      instance = echarts.init(container.value, undefined, { renderer: 'canvas' })
    }
    instance.setOption(option.value, true)
  }

  onMounted(() => {
    render()
    if (container.value && typeof ResizeObserver !== 'undefined') {
      observer = new ResizeObserver(() => instance?.resize())
      observer.observe(container.value)
    }
  })

  watch(option, render, { deep: true })
  // 容器常位于 v-if 分支里：加载完成前是 null，挂载时初始化不了，
  // 因此还要盯住容器本身，等它出现再补一次初始化。
  watch(container, (element) => {
    if (!element) return
    render()
    if (observer) {
      observer.disconnect()
      observer = new ResizeObserver(() => instance?.resize())
      observer.observe(element)
    }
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
