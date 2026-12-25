import type { HomeWidget } from '../api/types'

export const WIDGET_LABELS = {
  clock: '时钟',
  quote: '每日一言',
  random: '随机文章',
} satisfies Record<HomeWidget, string>

export const WIDGETS = Object.keys(WIDGET_LABELS) as HomeWidget[]

/** 旧配置显示默认组合。按固定顺序排列，显式保存空数组时不再显示。 */
export function homeWidgets(selected?: HomeWidget[], hasPosts = true): HomeWidget[] {
  return WIDGETS.filter(key => (selected ?? WIDGETS).includes(key) && (key !== 'random' || hasPosts))
}

// 使用访客本地日历日期，跨夏令时仍按天切换。
export function calendarDay(now: Date): number {
  return Date.UTC(now.getFullYear(), now.getMonth(), now.getDate()) / 86_400_000
}
