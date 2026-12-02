/**
 * 带「减少动效」判断的滚动。
 *
 * `scrollIntoView({ behavior: 'smooth' })` 不会自动尊重系统偏好——
 * 前庭功能敏感的用户（以及开省电模式的部分设备）会看到一段本不该有的滑动。
 * 全站需要「平滑滚到某个锚点」的地方都走这里，别各写各的。
 */
export function prefersReducedMotion(): boolean {
  // 老浏览器可能没有 matchMedia，当作「不减少」处理即可。
  // 用 globalThis 而不是 window：浏览器里两者是同一个对象，而单测环境没有 window。
  if (typeof globalThis.matchMedia !== 'function') return false
  return globalThis.matchMedia('(prefers-reduced-motion: reduce)').matches
}

/** 把元素滚到视口顶部（偏移由元素自己的 scroll-margin-top 决定）。 */
export function scrollToElement(element: HTMLElement, options: ScrollIntoViewOptions = {}): void {
  element.scrollIntoView({
    block: 'start',
    ...options,
    behavior: prefersReducedMotion() ? 'auto' : (options.behavior ?? 'smooth'),
  })
}

/** 回到页面顶部，遵循「减少动效」系统偏好。 */
export function scrollToTop(): void {
  window.scrollTo({
    top: 0,
    behavior: prefersReducedMotion() ? 'auto' : 'smooth',
  })
}
