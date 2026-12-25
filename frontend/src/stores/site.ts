/** 站点配置全局状态。 */

import { defineStore } from 'pinia'
import { ref } from 'vue'

import { fetchSiteConfig } from '../api/home'
import { fetchPlatformModules, type PlatformModules } from '../api/platform'
import type { SiteConfig } from '../api/types'
import { applyThemeVars, buildThemeVars } from '../utils/theme'

const DEFAULT_MODULES: PlatformModules = {
  home_mode: 'classic',
  enable_blog: true,
  enable_share: true,
  enable_exam: true,
  enable_portal: true,
  enable_tools: true,
  enable_sites: true,
}

export const useSiteStore = defineStore('site', () => {
  const config = ref<SiteConfig | null>(null)
  const backgroundReady = ref(false)
  const modules = ref<PlatformModules>({ ...DEFAULT_MODULES })
  const modulesReady = ref(false)
  const loading = ref(false)
  const error = ref<string | null>(null)

  /**
   * 站点配置的本地缓存。
   *
   * 站点配置要等接口回来才生效（首次约 136ms），在那之前页面是「没穿主题的」——
   * 会看到站点名、图标、背景从默认值跳成实际值，这就是「首次加载闪一下」的来源。
   * 缓存下来后，**后续访问**可以同步拿到并立刻应用，不再有这段空窗。
   */
  const CACHE_KEY = 'qingci:site-config'

  function readCache(): SiteConfig | null {
    try {
      const raw = localStorage.getItem(CACHE_KEY)
      return raw ? (JSON.parse(raw) as SiteConfig) : null
    } catch {
      // 隐私模式 / 数据损坏：当作没有缓存
      return null
    }
  }

  function writeCache(next: SiteConfig): void {
    try {
      localStorage.setItem(CACHE_KEY, JSON.stringify(next))
    } catch {
      // 隐私模式 / 配额满：忽略，只是下次仍要等接口
    }
  }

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
   * 静态标签只能写死一个文件路径。配置未设图标时**指回静态兜底**
   * （`public/favicon.svg`），不能移除标签——移除会让标签页图标在配置到达后
   * 从「有」变「没有」，正是「图标丢失」的来源。
   */
  function applyFavicon(url: string | null | undefined): void {
    let link = document.head.querySelector<HTMLLinkElement>('link[rel="icon"]')
    if (!url) {
      // 回落到静态兜底；链接不存在（旧构建）就补一个，404 无害
      if (!link) {
        link = document.createElement('link')
        link.rel = 'icon'
        document.head.appendChild(link)
      }
      link.href = '/favicon.svg'
      return
    }
    if (!link) {
      link = document.createElement('link')
      link.rel = 'icon'
      document.head.appendChild(link)
    }
    link.href = url
  }

  /**
   * 用本地缓存先把外观渲染出来（同步，不等待网络）。
   * 返回是否存在缓存，供调用方决定要不要立刻再拉一次最新。
   */
  function hydrateFromCache(): boolean {
    const cached = readCache()
    if (!cached) return false
    config.value = cached
    if (cached.site_name) document.title = cached.site_name
    applyTheme(cached)
    applyFavicon(cached.favicon)
    return true
  }

  /** 加载站点配置；已有数据时直接复用，force 为 true 则强制刷新。 */
  /**
   * 上一次写进 `document.title` 的站点名。
   *
   * 页面级标题由各视图的 `setPageMeta` 拼好（如「文章标题 · 清辞」）。配置是异步回来的，
   * 回来得晚一步时若无条件 `document.title = site_name`，就会把已经写好的页面标题
   * 盖成光秃秃一个站名——深链接直接进详情页时尤其明显。
   */
  let appliedSiteName = '清辞'

  function applySiteName(name: string | null | undefined): void {
    if (!name) return
    if (document.title !== '' && document.title !== appliedSiteName) return
    document.title = name
    appliedSiteName = name
  }

  let pending: Promise<SiteConfig | null> | undefined
  async function load(force = false): Promise<SiteConfig | null> {
    if (config.value && !force) return config.value

    if (pending) return pending
    pending = refreshConfig().finally(() => { pending = undefined })
    return pending
  }

  async function refreshConfig(): Promise<SiteConfig | null> {
    loading.value = true
    error.value = null
    try {
      const data = await fetchSiteConfig()
      config.value = data
      writeCache(data)
      applySiteName(data.site_name)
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
    // 写回缓存：不写的话，保存外观后刷新会先按**旧**缓存渲染一帧，
    // 再被接口结果纠正——用户看到的是「保存没生效，刷新一下才变」。
    writeCache(next)
    applySiteName(next.site_name)
    applyTheme(next)
    applyFavicon(next.favicon)
  }

  async function loadModules(): Promise<PlatformModules> {
    try {
      setModules(await fetchPlatformModules())
    } catch {
      // 网关暂不可用时，仍可按默认配置浏览经典首页。
      modulesReady.value = true
    }
    return modules.value
  }

  function setModules(next: PlatformModules): void {
    modules.value = { ...DEFAULT_MODULES, ...next }
    modulesReady.value = true
  }

  return { config, backgroundReady, modules, modulesReady, loading, error, load, loadModules, setModules, hydrateFromCache, setConfig }
})
