import { describe, expect, it } from 'vitest'

import { buildImageSrcset, heroImageIndexes, thumbUrlOf } from './image'

describe('thumbUrlOf', () => {
  it('站内 WebP 推导出缩略图路径', () => {
    expect(thumbUrlOf('/uploads/share/2026/10/abc.webp')).toBe(
      '/uploads/share/2026/10/abc_thumb.webp',
    )
  })

  it('外链返回 null（拿不到对应的缩略图）', () => {
    expect(thumbUrlOf('https://cdn.example.com/a.webp')).toBeNull()
  })

  it('非 WebP 返回 null（上传时没生成缩略图）', () => {
    expect(thumbUrlOf('/uploads/share/2026/10/a.png')).toBeNull()
    expect(thumbUrlOf('/uploads/share/2026/10/a.gif')).toBeNull()
  })
})

describe('buildImageSrcset', () => {
  it('同时给出缩略图与原图两个候选', () => {
    expect(buildImageSrcset('/uploads/blog/2026/10/abc.webp')).toBe(
      '/uploads/blog/2026/10/abc_thumb.webp 400w, /uploads/blog/2026/10/abc.webp 1600w',
    )
  })

  it('非站内 WebP 返回 null', () => {
    expect(buildImageSrcset('https://cdn.example.com/a.webp')).toBeNull()
    expect(buildImageSrcset('/uploads/blog/2026/10/a.png')).toBeNull()
    expect(buildImageSrcset('/uploads/blog/2026/10/a.gif')).toBeNull()
  })
})

describe('首页轮播图', () => {
  it('首屏只加载当前和下一张，关闭动画时不预取', () => {
    expect([...heroImageIndexes(5, 0, -1, true)]).toEqual([0, 1])
    expect([...heroImageIndexes(5, 0, -1, false)]).toEqual([0])
    expect([...heroImageIndexes(1, 0, -1, true)]).toEqual([0])
    expect([...heroImageIndexes(0, 0, -1, true)]).toEqual([])
  })
  it('手动跳转保留上一张淡出，末尾继续轮播时预取第一张', () => {
    expect([...heroImageIndexes(5, 4, 1, false)]).toEqual([4, 1])
    expect([...heroImageIndexes(5, 4, 1, true)]).toEqual([4, 1, 0])
  })
})
