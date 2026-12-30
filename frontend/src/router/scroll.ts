import type { RouteLocationNormalized, RouterScrollBehavior } from 'vue-router'

export function pageScroll(isCurrent: (route: RouteLocationNormalized) => boolean): RouterScrollBehavior {
  return (to, _from, savedPosition) => {
    // 浏览器前进/后退要回到原来的位置，否则长列表每次都要重新滚
    // out-in 切换时旧文章还在，列表也尚未加载。等目标列表渲染后再恢复滚动。
    if (savedPosition && savedPosition.top > 0 && to.meta.restoreList) {
      return new Promise<typeof savedPosition | false>(resolve => {
        const observer = new MutationObserver(check)
        const timer = window.setTimeout(() => finish(false), 8000)
        function finish(ready: boolean) {
          observer.disconnect()
          window.clearTimeout(timer)
          resolve(ready && savedPosition ? savedPosition : false)
        }
        function check() {
          if (!isCurrent(to)) finish(false)
          else if (Array.from(document.querySelectorAll('[data-list-ready="true"]'))
            .some(el => el.getAttribute('data-page-path') === to.path)) finish(true)
        }
        observer.observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ['data-list-ready'] })
        check()
      })
    }
    if (savedPosition) return savedPosition
    if (to.name === 'blog-post' && /^#heading-\d+$/.test(to.hash) && to.path !== _from.path) return false
    if (to.hash) {
      const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches
      // top 让标题不被吸顶导航遮住（与 global.css 的 scroll-margin-top 一致）
      return { el: to.hash, top: 88, behavior: reduced ? 'auto' : 'smooth' }
    }
    return { top: 0 }
  }
}
