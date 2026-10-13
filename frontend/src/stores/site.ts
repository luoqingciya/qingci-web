/** 站点配置全局状态。 */

import { defineStore } from 'pinia'
import { ref } from 'vue'

import { fetchSiteConfig } from '../api/home'
import type { SiteConfig } from '../api/types'
import { applyThemeVars, buildThemeVars } from '../utils/theme'

export const useSiteStore = defineStore('site', () => {
  const config = ref<SiteConfig | null>(null)
  const loading = ref(false)
  const error = ref<string | null>(null)

  /**
   * 把外观设置写进根元素的 CSS 变量。
   *
   * 放在 store 里而不是组件里：主题是全站的，任何组件都可能先挂载；
   * 而且后台改完设置后只需要重新调用一次 `load(true)` 就能即时生效。
   */
  function applyTheme(next: SiteConfig): void {
    applyThemeVars(buildThemeVars(next.theme))
  }

  /**
   * 把站点图标写进 `<head>` 的 `link[rel="icon"]`。
   *
   * 用 JS 而不是 `index.html` 里的静态标签：图标由后台配置、随站点数据一起到达，
   * 静态标签只能写死一个文件路径。留空时移除该标签，回落到浏览器默认图标。
   */
  function applyFavicon(url: string | null | undefined): void {
    let link = document.head.querySelector<HTMLLinkElement>('link[rel="icon"]')
    if (!url) {
      link?.remove()
      return
    }
    if (!link) {
      link = document.createElement('link')
      link.rel = 'icon'
      document.head.appendChild(link)
    }
    link.href = url
  }

  /** 加载站点配置；已有数据时直接复用，force 为 true 则强制刷新。 */
  async function load(force = false): Promise<SiteConfig | null> {
    if (config.value && !force) return config.value

    loading.value = true
    error.value = null
    try {
      const data = await fetchSiteConfig()
      config.value = data
      if (data.site_name) document.title = data.site_name
      applyTheme(data)
      applyFavicon(data.favicon)
      return data
    } catch (err) {
      error.value = err instanceof Error ? err.message : '站点配置加载失败'
      return null
    } finally {
      loading.value = false
    }
  }

  /** 后台保存设置后直接更新本地状态，省掉一次请求。 */
  function setConfig(next: SiteConfig): void {
    config.value = next
    if (next.site_name) document.title = next.site_name
    applyTheme(next)
    applyFavicon(next.favicon)
  }

  return { config, loading, error, load, setConfig }
})
