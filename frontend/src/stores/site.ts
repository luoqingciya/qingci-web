/** 站点配置全局状态。 */

import { defineStore } from 'pinia'
import { ref } from 'vue'

import { fetchBootstrap, fetchSiteConfig } from '../api/home'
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

  function applyAppearance(next: SiteConfig): void {
    applyThemeVars(buildThemeVars(next.theme))
    const link = document.head.querySelector<HTMLLinkElement>('link[rel="icon"]') ?? document.createElement('link')
    link.rel = 'icon'
    link.href = next.favicon || '/favicon.svg'
    if (!link.isConnected) document.head.appendChild(link)
  }

  /**
   * 用本地缓存先把外观渲染出来（同步，不等待网络）。
   * 返回是否存在缓存，供调用方决定要不要立刻再拉一次最新。
   */
  function hydrateFromCache(): boolean {
    const cached = readCache()
    if (!cached) return false
    config.value = cached
    applySiteName(cached.site_name)
    applyAppearance(cached)
    return true
  }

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

  // 读请求可共享。后台写入成功会使在途读取失效，迟到的响应不能回滚配置。
  let pending: Promise<SiteConfig | null> | undefined
  let pendingModules: Promise<PlatformModules> | undefined

  let starting: Promise<void> | undefined
  let siteRevision = 0
  let moduleRevision = 0
  function bootstrap(): Promise<void> {
    if (starting) return starting
    const currentSite = siteRevision
    const currentModules = moduleRevision
    loading.value = true
    starting = fetchBootstrap().then(({ config: next, modules: flags }) => {
      // 独立的编辑器读取或保存优先于尚未返回的首次请求。
      if (siteRevision === currentSite && !pending) setConfig(next)
      if (moduleRevision === currentModules && !pendingModules) setModules(flags)
    }).catch(async () => {
      // 升级期间兼容仍在运行的旧网关，单项失败不会拖垮另一个入口。
      await Promise.all([
        siteRevision === currentSite && load(true),
        moduleRevision === currentModules && loadModules(),
      ])
    }).finally(() => {
      starting = undefined
      if (!pending) loading.value = false
    })
    return starting
  }

  async function load(force = false): Promise<SiteConfig | null> {
    if (config.value && !force) return config.value
    if (starting && !force) { await starting; return config.value }
    if (pending) return pending
    loading.value = true
    error.value = null
    const request = fetchSiteConfig()
      .then(data => {
        if (pending === request) setConfig(data)
        return config.value
      })
      .catch(err => {
        if (pending !== request) return config.value
        error.value = err instanceof Error ? err.message : '站点配置加载失败'
        return null
      })
      .finally(() => {
        if (pending === request) {
          pending = undefined
          loading.value = false
        }
      })
    pending = request
    return request
  }

  function setConfig(next: SiteConfig): void {
    siteRevision++
    pending = undefined
    loading.value = false
    error.value = null
    config.value = next
    writeCache(next)
    applySiteName(next.site_name)
    applyAppearance(next)
  }

  // 编辑器必须取得服务器原值才能提交完整模块配置；公开页可在断网时保留上次结果。
  async function refreshModules(): Promise<PlatformModules> {
    if (pendingModules) return pendingModules
    const request = fetchPlatformModules()
      .then(data => {
        if (pendingModules === request) setModules(data)
        return modules.value
      })
      .catch(err => {
        if (pendingModules === request) throw err
        return modules.value
      })
      .finally(() => {
        if (pendingModules === request) pendingModules = undefined
        modulesReady.value = true
      })
    pendingModules = request
    return request
  }

  async function loadModules(): Promise<PlatformModules> {
    try {
      return await refreshModules()
    } catch {
      return modules.value
    }
  }

  function setModules(next: PlatformModules): void {
    moduleRevision++
    pendingModules = undefined
    modules.value = { ...DEFAULT_MODULES, ...next }
    modulesReady.value = true
  }

  return {
    config, backgroundReady, modules, modulesReady, loading, error,
    bootstrap, load, loadModules, refreshModules, setModules, hydrateFromCache, setConfig,
  }
})
