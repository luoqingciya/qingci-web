import { expect, it } from 'vitest'
import { certificateDomains, hostname, matchesDomain } from './domains'

it('证书泛域名只覆盖一层，跨页链接使用 URL 主机名', () => {
  expect(matchesDomain('*.example.org', hostname('https://Blog.Example.org:8443/path'))).toBe(true)
  expect(matchesDomain('*.example.org', 'x.blog.example.org')).toBe(false)
  expect(matchesDomain('*.example.org', 'example.org')).toBe(false)
  expect(hostname('/local')).toBe('')
})

it('多域名证书完整保留主域、通配符和所有 SAN，忽略重复项', () => {
  const names = Array.from({ length: 25 }, (_, i) => `service-${i}.example.org`)
  expect(certificateDomains({
    primary_domain: 'Example.org',
    domains: ['*.example.org', ...names, 'example.org', ''],
  })).toEqual(['example.org', '*.example.org', ...names])
  expect(certificateDomains({ primary_domain: 'admin.example.org', domains: [] })).toEqual(['admin.example.org'])
})
