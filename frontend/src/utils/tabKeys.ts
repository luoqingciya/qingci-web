/** 方向键在同组标签间移动，按 Enter 或空格才激活，避免仅浏览就重置表单。 */
export function moveTabFocus(event: KeyboardEvent) {
  if (event.altKey || event.ctrlKey || event.metaKey || event.isComposing) return
  const list = event.currentTarget as HTMLElement
  const tabs = Array.from(list.querySelectorAll<HTMLButtonElement>('button[role="tab"]:enabled'))
  const i = tabs.indexOf(event.target as HTMLButtonElement)
  if (i < 0) return
  const next = { ArrowLeft: i - 1, ArrowRight: i + 1, Home: 0, End: tabs.length - 1 }
  if (!Object.hasOwn(next, event.key)) return
  event.preventDefault()
  tabs[(next[event.key as keyof typeof next] + tabs.length) % tabs.length].focus()
}
