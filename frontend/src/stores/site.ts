/** 站点配置全局状态。 */

import { defineStore } from 'pinia'
import { ref } from 'vue'

import { fetchSiteConfig } from '../api/home'
import type { SiteConfig } from '../api/types'

export const useSiteStore = defineStore('site', () => {
  const config = ref<SiteConfig | null>(null)
  const loading = ref(false)
  const error = ref<string | null>(null)

  /** 加载站点配置；已有数据时直接复用，force 为 true 则强制刷新。 */
  async function load(force = false): Promise<SiteConfig | null> {
    if (config.value && !force) return config.value

    loading.value = true
    error.value = null
    try {
      const data = await fetchSiteConfig()
      config.value = data
      if (data.site_name) document.title = data.site_name
      return data
    } catch (err) {
      error.value = err instanceof Error ? err.message : '站点配置加载失败'
      return null
    } finally {
      loading.value = false
    }
  }

  return { config, loading, error, load }
})
