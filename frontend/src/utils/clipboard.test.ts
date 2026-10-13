import { describe, expect, it } from 'vitest'

import { isImageFile, pickImageFiles } from './clipboard'

function file(name: string, type: string): File {
  // 只用到 name / type 两个字段，用最小对象冒充即可
  return { name, type } as File
}

describe('isImageFile', () => {
  it('按 MIME 判断，认常见图片类型', () => {
    expect(isImageFile(file('a.png', 'image/png'))).toBe(true)
    expect(isImageFile(file('a.webp', 'image/webp'))).toBe(true)
    expect(isImageFile(file('a.svg', 'image/svg+xml'))).toBe(true)
  })

  it('不把非图片当图片', () => {
    expect(isImageFile(file('a.txt', 'text/plain'))).toBe(false)
    expect(isImageFile(file('a.pdf', 'application/pdf'))).toBe(false)
    expect(isImageFile(file('', ''))).toBe(false)
  })

  it('不看扩展名——改名成 .png 的文本文件不算图片', () => {
    expect(isImageFile(file('fake.png', 'text/plain'))).toBe(false)
  })
})

describe('pickImageFiles', () => {
  it('从混合列表里只挑图片，并保持原顺序', () => {
    const files = [
      file('a.png', 'image/png'),
      file('readme.txt', 'text/plain'),
      file('b.jpg', 'image/jpeg'),
    ]

    expect(pickImageFiles(files).map((item) => item.name)).toEqual(['a.png', 'b.jpg'])
  })

  it('没有图片时返回空数组（纯文本粘贴走这条路径，调用方据此放行）', () => {
    expect(pickImageFiles([file('readme.txt', 'text/plain')])).toEqual([])
  })

  it('null / undefined 安全返回空数组', () => {
    expect(pickImageFiles(null)).toEqual([])
    expect(pickImageFiles(undefined)).toEqual([])
  })
})
