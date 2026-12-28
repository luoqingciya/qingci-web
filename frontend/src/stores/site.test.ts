import type { SiteConfig } from '../api/types'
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

describe('站点设置的并发读写', () => {
  beforeEach(() => { setActivePinia(createPinia()) })

  it('首页和设置页复用并发请求，读取失败时仅首页允许回退', async () => {
    const site = useSiteStore()
    vi.mocked(fetchPlatformModules).mockClear().mockRejectedValueOnce(new Error('offline'))
    const visitor = site.loadModules()
    await expect(site.refreshModules()).rejects.toThrow('offline')
    expect((await visitor).home_mode).toBe('classic')
    expect(fetchPlatformModules).toHaveBeenCalledTimes(1)
    vi.mocked(fetchPlatformModules).mockResolvedValueOnce({ ...site.modules, enable_blog: false })
    expect((await site.refreshModules()).enable_blog).toBe(false)
  })

  it('保存成功后，迟到的旧开关和读取错误都不会覆盖最终结果', async () => {
    const site = useSiteStore()
    vi.mocked(fetchPlatformModules).mockResolvedValueOnce({ ...site.modules, enable_blog: true })
    const earlier = site.loadModules()
    site.setModules({ ...site.modules, enable_blog: false })
    expect((await earlier).enable_blog).toBe(false)
    vi.mocked(fetchPlatformModules).mockRejectedValueOnce(new Error('offline'))
    const stale = site.refreshModules()
    site.setModules({ ...site.modules, enable_portal: false })
    expect((await stale).enable_portal).toBe(false)
    expect(site.modules.enable_blog).toBe(false)
  })
})

it('刚保存的外观不会被较早发出的读取覆盖，已有页面标题保持不变', async () => {
  setActivePinia(createPinia())
  const site = useSiteStore()
  const icon = { isConnected: true, href: '' }
  const saved = { site_name: '新站名', theme: {}, favicon: '/new.ico' } as SiteConfig
  vi.stubGlobal('document', { title: '站点设置', head: { querySelector: () => icon } })
  try {
    vi.mocked(fetchSiteConfig).mockResolvedValueOnce({ ...saved, site_name: '旧站名', favicon: '/old.ico' })
    const earlier = site.load(true)
    site.setConfig(saved)
    expect(await earlier).toEqual(saved)
    expect(site.config).toEqual(saved)
    expect(document.title).toBe('站点设置')
    expect(icon.href).toBe('/new.ico')
    expect(site.loading).toBe(false)
  } finally {
    vi.unstubAllGlobals()
  }
})
