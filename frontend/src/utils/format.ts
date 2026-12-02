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

/**
 * ISO 8601（UTC）→ `DateTimeField` 需要的本地 `YYYY-MM-DDTHH:mm`。
 *
 * 两端口径不同：``DateTimeField`` 的值是**本地时间、无时区**，而后端统一存 UTC。
 * 编辑一条已有记录时必须先转本地再填进表单，否则每次打开表单都会把时间
 * 往前挪一个时区（东八区就是 8 小时），保存后越来越早。
 *
 * 保存时反向用 ``new Date(localValue).toISOString()`` 转回 UTC。
 */
export function toLocalInput(iso: string | null | undefined): string {
  if (!iso) return ''
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return ''
  const pad = (value: number) => String(value).padStart(2, '0')
  return (
    `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}` +
    `T${pad(date.getHours())}:${pad(date.getMinutes())}`
  )
}
