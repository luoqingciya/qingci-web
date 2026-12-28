import { createPinia, setActivePinia } from 'pinia'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createMemoryHistory, createRouter } from 'vue-router'
import { useAuthStore } from '../stores/auth'
import { afterLogin, checkAccess } from './access'
import { devRoutes, productionRoutes } from './routes'

function routerFor(host?: string) {
  return createRouter({
    history: createMemoryHistory(),
    routes: host ? productionRoutes(host) : devRoutes(),
  })
}

const local = routerFor()

describe('网站路由', () => {
  it('开发路径和各生产域名解析为同名页面，生产不注册演练页及其他域的页面', () => {
    for (const area of ['www', 'admin', 'blog', 'share', 'exam']) {
      const router = routerFor(area + '.example.org')
      const prefix = area === 'www' ? '' : '/' + area
      expect(router.hasRoute('dev-probe')).toBe(false)
      expect(router.hasRoute('admin-dashboard')).toBe(area === 'admin')
      for (const record of router.getRoutes()) {
        if (!record.name || record.path.includes('pathMatch')) continue
        const path = record.path.replace(/:\w+/g, '123')
        const expected = router.resolve(path)
        const actual = local.resolve(prefix + path)
        expect(expected.name).toBe(record.name)
        expect(actual.name).toBe(record.name)
        expect(actual.meta).toEqual(expected.meta)
      }
    }
  })

  it('管理业务页全部需要会话，登录、初始化和未知路径独立处理', () => {
    const admin = routerFor('admin.example.org')
    for (const record of admin.getRoutes()) {
      if (record.redirect || record.name === 'admin-not-found') continue
      const access = record.name === 'admin-login' ? 'login' : record.name === 'admin-setup' ? 'setup' : 'admin'
      expect(record.meta.access, record.path).toBe(access)
      expect(record.meta.indexable).toBeFalsy()
    }
    expect(admin.resolve('/missing').name).toBe('admin-not-found')
  })

  it('区分特殊路径、模块开关和页面收录权限', () => {
    expect(local.resolve('/exam/wrongbook').name).toBe('exam-wrongbook')
    expect(local.resolve('/blog/search').meta).toMatchObject({ platformModule: 'enable_blog', restoreList: true })
    expect(local.resolve('/blog/archive/2026').meta.indexable).toBe(true)
    expect(local.resolve('/cube').meta.platformModule).toBe('enable_tools')
    for (const path of ['/blog/search', '/blog/a/b', '/exam/abc', '/p/abc', '/d/abc', '/admin/settings']) {
      expect(local.resolve(path).meta.indexable, path).toBeFalsy()
    }
  })

  it('登录后保留有效后台路径、筛选及锚点，拒绝外部地址和重复登录', () => {
    const target = '/admin/certs?tab=redirects#list'
    expect(afterLogin(local, target)).toBe(target)
    expect(afterLogin(local, '/admin/setup')).toBe('/admin/setup')
    const prod = routerFor('admin.example.org')
    expect(afterLogin(prod, '/exams/3/stats')).toBe('/exams/3/stats')
    for (const invalid of [null, ['a'], '//other.org', '/\\other.org', 'https://other.org', '/blog', '/admin/login', '/admin/missing']) {
      expect(afterLogin(local, invalid)).toEqual({ name: 'admin-dashboard' })
    }
  })
})

describe('后台路由守卫', () => {
  beforeEach(() => { setActivePinia(createPinia()) })
  const access = (path: string) => checkAccess(local.resolve(path))

  it('公开页面无需拉取管理员状态，网关异常时仍拦截业务页面', async () => {
    const auth = useAuthStore()
    const load = vi.spyOn(auth, 'ensureLoaded').mockRejectedValue(new Error('offline'))
    expect(await access('/blog')).toBe(true)
    expect(load).not.toHaveBeenCalled()
    expect(await access('/admin/login')).toBe(true)
    expect(await access('/admin/setup')).toBe(true)
    expect(await access('/admin/posts?page=2')).toEqual({
      name: 'admin-login', query: { redirect: '/admin/posts?page=2' },
    })
  })

  it('覆盖首次初始化、续绑 Passkey 与完成绑定后的访问规则', async () => {
    const auth = useAuthStore()
    auth.loaded = true
    expect(await access('/admin/login')).toEqual({ name: 'admin-setup' })
    expect(await access('/admin/setup')).toBe(true)
    auth.initialized = true
    expect(await access('/admin/setup')).toEqual({ name: 'admin-login', query: { redirect: '/admin/setup' } })
    auth.user = { id: 1, username: 'user', display_name: 'User' }
    expect(await access('/admin/setup')).toBe(true)
    auth.markPasskeyRegistered()
    expect(await access('/admin/setup')).toEqual({ name: 'admin-dashboard' })
    expect(await access('/admin/security')).toBe(true)
    auth.markSessionExpired()
    expect(await access('/admin/security')).toEqual({ name: 'admin-login', query: { redirect: '/admin/security' } })
  })
})
