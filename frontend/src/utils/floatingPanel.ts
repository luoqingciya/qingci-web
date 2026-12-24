/** 保持弹层在触发器所在的 DOM 内，借助浏览器顶层避开表格或对话框的 overflow。 */
export function positionFloatingPanel(panel: HTMLElement, anchor: DOMRect, width: number, limit: number) {
  if (typeof panel.showPopover !== 'function' || !panel.isConnected) return false
  if (!panel.matches(':popover-open')) panel.showPopover()
  positionFixedPanel(panel, anchor, width, limit)
  return true
}

/** 在视口内按触发器的起点或终点定位，空间不足时换向并允许面板内部滚动。 */
export function positionFixedPanel(
  panel: HTMLElement, anchor: DOMRect, width: number, limit: number, align: 'start' | 'end' = 'start',
) {
  const gap = 6
  const margin = 12
  const maxWidth = Math.min(width, window.innerWidth - 2 * margin)
  panel.style.width = maxWidth + 'px'
  const left = align === 'end' ? anchor.right - maxWidth : anchor.left
  panel.style.left = Math.max(margin, Math.min(left, window.innerWidth - maxWidth - margin)) + 'px'
  const below = window.innerHeight - anchor.bottom - margin - gap
  const above = anchor.top - margin - gap
  const up = below < Math.min(panel.scrollHeight + 2, limit) && above > below
  const available = up ? above : below
  panel.style.maxHeight = Math.min(limit, Math.max(0, available)) + 'px'
  const top = up ? anchor.top - panel.offsetHeight - gap : anchor.bottom + gap
  panel.style.top = Math.max(margin, Math.min(top, window.innerHeight - panel.offsetHeight - margin)) + 'px'
}
