import { createPinia, setActivePinia } from 'pinia'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { fetchSiteConfig } from '../api/home'
import { fetchPlatformModules } from '../api/platform'
import { useSiteStore } from './site'

vi.mock('../api/platform', () => ({ fetchPlatformModules: vi.fn() }))
vi.mock('../api/home', () => ({ fetchSiteConfig: vi.fn() }))

describe('站点模块', () => {
  beforeEach(() => { setActivePinia(createPinia()) })

  it('共享并发的外观请求，失败后可以重新加载', async () => {
    const site = useSiteStore()
    vi.mocked(fetchSiteConfig).mockRejectedValue(new Error('offline'))
    await Promise.all([site.load(), site.load(true)])
    expect(fetchSiteConfig).toHaveBeenCalledTimes(1)
    expect(site.error).toBe('offline')
    await site.load(true)
    expect(fetchSiteConfig).toHaveBeenCalledTimes(2)
  })

  it('在开关返回后才标记就绪，无需等待站点外观', async () => {
    const site = useSiteStore()
    vi.mocked(fetchPlatformModules).mockResolvedValueOnce({
      ...site.modules, home_mode: 'portal', enable_blog: false,
    })
    const request = site.loadModules()
    expect(site.modulesReady).toBe(false)
    await request
    expect(site.modulesReady).toBe(true)
    expect(site.modules.home_mode).toBe('portal')
    expect(site.modules.enable_blog).toBe(false)
    expect(site.config).toBeNull()
  })

  it('网关异常时首次加载回落经典首页，刷新失败保留已知开关', async () => {
    const site = useSiteStore()
    vi.mocked(fetchPlatformModules).mockRejectedValue(new Error('offline'))
    await site.loadModules()
    expect(site.modulesReady).toBe(true)
    expect(site.modules.home_mode).toBe('classic')
    site.setModules({ ...site.modules, enable_portal: false })
    await site.loadModules()
    expect(site.modules.enable_portal).toBe(false)
  })
})
