import { describe, expect, it } from 'vitest'

import { formatFileSize, matchesAccept } from './file'

function file(name: string, type: string): File {
  return new File(['x'], name, { type })
}

describe('matchesAccept', () => {
  it('没有 accept 时一律放行', () => {
    expect(matchesAccept(file('a.bin', ''))).toBe(true)
  })

  it('按扩展名匹配', () => {
    expect(matchesAccept(file('cover.PNG', ''), '.png,.jpg')).toBe(true)
    expect(matchesAccept(file('cover.gif', ''), '.png,.jpg')).toBe(false)
  })

  it('按通配 MIME 匹配', () => {
    expect(matchesAccept(file('a.webp', 'image/webp'), 'image/*')).toBe(true)
    expect(matchesAccept(file('a.mp4', 'video/mp4'), 'image/*')).toBe(false)
  })

  it('按具体 MIME 匹配，且大小写不敏感', () => {
    expect(matchesAccept(file('a.svg', 'image/svg+xml'), 'image/svg+xml')).toBe(true)
    expect(matchesAccept(file('a.pdf', 'application/pdf'), 'image/png')).toBe(false)
  })
})

describe('formatFileSize', () => {
  it('小于 1MB 用 KB，否则用 MB', () => {
    expect(formatFileSize(512 * 1024)).toBe('512 KB')
    expect(formatFileSize(2.5 * 1024 * 1024)).toBe('2.5 MB')
  })
})
