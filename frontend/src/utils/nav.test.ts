import { afterEach, describe, expect, it, vi } from 'vitest'
import { pageAddress } from '../composables/usePageMeta'
import { contactHref, examUrl, legacyToolUrl, portalHref, postPath, postUrl, publicUrl } from './nav'

function at(origin: string, dev = false) {
  vi.stubEnv('DEV', dev)
  vi.stubGlobal('window', { location: new URL(origin) })
}
afterEach(() => {
  vi.unstubAllGlobals()
  vi.unstubAllEnvs()
})

describe('可复制地址', () => {
  it('管理域名不混入公开工具、文章或考试链接，保留非标准端口', () => {
    at('https://admin.example.org:8443')
    expect(publicUrl('/p/ABC')).toBe('https://www.example.org:8443/p/ABC')
    expect(examUrl('aB_12')).toBe('https://exam.example.org:8443/aB_12')
    expect(postUrl('lü 雨?#')).toBe('https://blog.example.org:8443/l%C3%BC%20%E9%9B%A8%3F%23')
    expect(postPath('a/b')).toBe('/a%2Fb')
    expect(postUrl(42)).toBe('https://blog.example.org:8443/42')
  })

  it('本地复制完整地址，路由跳转只使用路径', () => {
    at('http://localhost:5173', true)
    expect(publicUrl('/d/X')).toBe('http://localhost:5173/d/X')
    expect(examUrl('aB')).toBe('http://localhost:5173/exam/aB')
    expect(postUrl('my-post')).toBe('http://localhost:5173/blog/my-post')
    expect(postPath('my-post')).toBe('/blog/my-post')
    expect(legacyToolUrl('/d/X')).toBeUndefined()
  })

  it('仅在管理子域修正旧版单段分享链接', () => {
    at('https://admin.example.org')
    expect(legacyToolUrl('/d/Ab_1')).toBe('https://www.example.org/d/Ab_1')
    expect(legacyToolUrl('/p/Ab-1?x=3#code')).toBe('https://www.example.org/p/Ab-1?x=3#code')
    for (const path of ['/posts', '//evil.test', '/p/../admin', '/p/%2Fbad', '/d/a/b']) {
      expect(legacyToolUrl(path)).toBeUndefined()
    }
    at('https://www.example.org')
    expect(legacyToolUrl('/p/abc')).toBeUndefined()
  })

  it('各子域的导航统一打开主站服务，禁止路径越过站点边界', () => {
    at('https://share.example.org')
    expect(portalHref('/s/docs/?lang=zh#one')).toBe('https://www.example.org/s/docs/?lang=zh#one')
    expect(portalHref('https://other.example.org/a?b')).toBe('https://other.example.org/a?b')
    expect(contactHref('mailto:me@example.org')).toBe('mailto:me@example.org')
    expect(contactHref('mailto:')).toBeUndefined()
    expect(contactHref('javascript:void(0)')).toBeUndefined()
    for (const raw of ['javascript:void(0)', '//evil.test', '/\\evil.test', '/\n/evil.test', 'https://', 'https:///a']) {
      expect(portalHref(raw)).toBeUndefined()
      expect(() => publicUrl(raw)).toThrow()
    }
  })
})

describe('分享卡片网址', () => {
  const base = 'https://blog.example.org/'
  it('详情页去除参数和锚点，列表只保留当前板块的筛选', () => {
    expect(pageAddress(base + 'my-post/?page=1&tag=a#title')).toBe(base + 'my-post')
    expect(pageAddress(base + '?tag=a%26b&tag=other&category=+web+&page=003&mood=t&token=secret#x', 'blog'))
      .toBe(base + '?category=web&tag=a%26b&page=3')
    expect(pageAddress('http://localhost:5173/share?tag=x&mood=hi&page=1', 'share'))
      .toBe('http://localhost:5173/share/?mood=hi')
  })
  it('忽略无效筛选值', () => {
    for (const page of ['1','0','%2B5','3.5','4294967296']) {
      expect(pageAddress(base + '?tag=a%0Db&category=' + 'x'.repeat(65) + '&page=' + page, 'blog')).toBe(base)
    }
  })
})
