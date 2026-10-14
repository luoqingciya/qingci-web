/** 展示层格式化工具。 */

/** ISO 8601（UTC）→ 本地日期，如 2026-10-12。 */
export function formatDate(iso: string | null | undefined): string {
  if (!iso) return ''
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return ''
  const pad = (value: number) => String(value).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`
}

/** ISO 8601（UTC）→ 本地日期时间，如 2026-10-12 14:30。 */
export function formatDateTime(iso: string | null | undefined): string {
  if (!iso) return ''
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return ''
  const pad = (value: number) => String(value).padStart(2, '0')
  return `${formatDate(iso)} ${pad(date.getHours())}:${pad(date.getMinutes())}`
}

/**
 * ISO 8601（UTC）→ 本地月日，如 `10-12`。
 *
 * 归档页的年份已经是分组标题了，每条再带一次年份既重复又占宽度。
 */
export function formatMonthDay(iso: string | null | undefined): string {
  const full = formatDate(iso)
  return full ? full.slice(5) : ''
}

/** 截断长文本。 */
export function truncate(value: string, limit: number): string {
  return value.length > limit ? `${value.slice(0, limit)}…` : value
}
