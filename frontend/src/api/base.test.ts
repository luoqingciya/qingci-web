import axios from 'axios'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { apiBase } from './base'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.unstubAllEnvs()
  vi.resetModules()
})

describe('网站 API 地址', () => {
  it.each([
    [undefined, '/api/v1'],
    ['/api/', '/api/v1'],
    ['/edge', '/edge/api/v1'],
    ['https://api', 'https://api/api/v1'],
    ['https://example.org', 'https://example.org/api/v1'],
    ['https://example.org/edge/', 'https://example.org/edge/api/v1'],
    ['https://example.org/edge/api', 'https://example.org/edge/api/v1'],
    ['https://example.org/api/v1/', 'https://example.org/api/v1'],
  ])('兼容原地址 %s，版本前缀只拼一次', (configured, expected) => {
    expect(apiBase(configured)).toBe(expected)
  })

  it('常规请求、浏览器下载和 WebSSH 都走同一版本', async () => {
    vi.stubEnv('VITE_API_BASE', '')
    vi.stubGlobal('window', { location: { origin: 'http://localhost:5173' } })
    const { request } = await import('./client')
    const { QUESTION_TEMPLATE_JSON, snapshotFileUrl } = await import('./exam')
    const { certificateDownloadUrl } = await import('./ssl')
    const { logDownloadUrl } = await import('./ops')
    const { shellWsUrl } = await import('./shell')
    const url = await request<string>({
      url: '/home/config',
      adapter: async config => ({
        data: { code: 0, data: axios.getUri(config) }, status: 200, statusText: 'OK', headers: {}, config,
      }),
    })
    expect(url).toBe('/api/v1/home/config')
    expect(QUESTION_TEMPLATE_JSON).toBe('/api/v1/exam/questions/template.json')
    expect(snapshotFileUrl(7)).toBe('/api/v1/exam/proctor/snapshots/7/file')
    expect(certificateDownloadUrl(4, 'fullchain')).toBe('/api/v1/ssl/certificates/4/download?part=fullchain')
    expect(logDownloadUrl('app')).toBe('/api/v1/ops/logs/download?source=app')
    expect(shellWsUrl()).toBe('ws://localhost:5173/api/v1/shell/ws')
  })

  it('自定义 HTTPS 网关的票据不会重复拼接版本前缀', async () => {
    vi.stubEnv('VITE_API_BASE', 'https://gw.example.org/edge/api/')
    vi.stubGlobal('window', { location: { origin: 'https://admin.example.org' } })
    const { shellWsUrl } = await import('./shell')
    expect(shellWsUrl('/api/v1/shell/ws')).toBe('wss://gw.example.org/edge/api/v1/shell/ws')
    expect(() => shellWsUrl('//other.example.org/shell/ws')).toThrow('路径无效')
  })
})
