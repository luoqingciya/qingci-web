import { expect, it } from 'vitest'
import { hostname, matchesDomain } from './domains'

it('证书泛域名只覆盖一层，跨页链接使用 URL 主机名', () => {
  expect(matchesDomain('*.example.org', hostname('https://Blog.Example.org:8443/path'))).toBe(true)
  expect(matchesDomain('*.example.org', 'x.blog.example.org')).toBe(false)
  expect(matchesDomain('*.example.org', 'example.org')).toBe(false)
  expect(hostname('/local')).toBe('')
})
