import { describe, expect, it } from 'vitest'
import type { RedirectRulePayload } from '../api/platform'
import { redirectErrors } from './redirectRules'

const base: RedirectRulePayload = {
  domain: 'old.example.com', source_path: '/', target_url: '/archive',
  enabled: true, name: '旧博客', remark: '', status_code: 302,
}

describe('重定向表单', () => {
  it('站点根路径仅匹配 /，整域名模式必须指向另一个主机', () => {
    expect(redirectErrors(base)).toEqual({})
    const all = { ...base, source_path: '/*' }
    expect(redirectErrors(all).target_url).toBeTruthy()
    expect(redirectErrors({ ...all, target_url: 'http://OLD.example.com./home' }).target_url).toBeTruthy()
    expect(redirectErrors({ ...all, target_url: 'https://new.example.com/?lang=zh#top' })).toEqual({})
  })

  it('精确来源支持中文和区分大小写，拒绝不同写法的自跳转', () => {
    const rule = { ...base, source_path: '/博客/Post' }
    expect(redirectErrors({ ...rule, target_url: '/博客/post' })).toEqual({})
    expect(redirectErrors({ ...rule, target_url: '/%E5%8D%9A%E5%AE%A2/Post?q=1' }).target_url).toBeTruthy()
    expect(redirectErrors({ ...rule, source_path: '/' + '博'.repeat(85) }).source_path).toBeTruthy()
  })

  it.each(['//path', '/a?x=1', '/a#b', '/a/../b', '/x/*', '/API/home', '/.well-known/x', '/nginx-health', '/_qingci_auth/x'])(
    '拒绝无效或受保护的来源 %s',
    source_path => expect(redirectErrors({ ...base, source_path }).source_path).toBeTruthy(),
  )

  it.each(['//host/a', 'https://u:p@host', 'javascript:alert(1)', '/a%00', '/a%zz', 'http://', 'https://host/a b'])(
    '拒绝无效目标 %s',
    target_url => expect(redirectErrors({ ...base, target_url }).target_url).toBeTruthy(),
  )

  it.each(['', 'https://example.com', 'host:8000', '*.example.com', 'a..b', '-host.example'])(
    '来源域名不接受 %s',
    domain => expect(redirectErrors({ ...base, domain }).domain).toBeTruthy(),
  )
})
