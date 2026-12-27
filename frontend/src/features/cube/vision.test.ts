import { describe, expect, it } from 'vitest'
import { FACES } from './logic'
import { colors } from './model'
import { recognizeFace } from './vision'

const stickers = 'URFDLBRDU'
function rgb(face: string) {
  return [1, 3, 5].map(i => parseInt(colors[face].slice(i, i + 2), 16))
}

// x、y 为贴纸内的归一化坐标。刻意让画幅边长不能被 3 整除。
function scan(pixel: (cell: number, x: number, y: number) => number[]) {
  const width = 127
  const height = 127
  const data = new Uint8ClampedArray(width * height * 4)
  for (let i = 0; i < width * height; i++) {
    const x = (i % width + 0.5) * 3 / width
    const y = (Math.floor(i / width) + 0.5) * 3 / height
    const [r, g, b, a = 255] = pixel(Math.floor(y) * 3 + Math.floor(x), x % 1, y % 1)
    data.set([r, g, b, a], i * 4)
  }
  return recognizeFace({ width, height, data })
}

const expected = [...stickers].map(color => ({ color, uncertain: false }))
const unknown = { color: '?', uncertain: true }

describe('魔方九宫格取色', () => {
  it('按编辑器实际配色从左上读到右下，包含真实中心色', () => {
    expect(scan(i => rgb(stickers[i]))).toEqual(expected)
  })

  it('识别暖白、深红、亮绿、柠檬黄、橙和深蓝的实体贴纸配色', () => {
    const plastic: Record<string, number[]> = {
      U: [220, 214, 198], R: [180, 16, 30], F: [40, 215, 43],
      D: [248, 247, 18], L: [245, 90, 13], B: [15, 55, 153],
    }
    expect(scan(i => plastic[stickers[i]])).toEqual(expected)
  })

  it('忽略外沿、局部高光与阴影', () => {
    const cells = scan((i, x, y) => {
      if (Math.min(x, y, 1 - x, 1 - y) < 0.23) return [8, 8, 8]
      if (Math.hypot(x - 0.5, y - 0.5) < 0.1) return [255, 255, 255]
      return rgb(stickers[i]).map(channel => channel * (0.42 + x * 0.55))
    })
    expect(cells).toEqual(expected)
  })

  it('有格缝的六种同色整面可以确认', () => {
    for (const face of FACES) {
      const cells = scan((_, x, y) => Math.min(x, y, 1 - x, 1 - y) < 0.05 ? [12, 12, 12] : rgb(face))
      expect(cells).toEqual(Array(9).fill({ color: face, uncertain: false }))
    }
  })

  it('暗场、透明、紫色不猜色，纯白和纯色背景需要复核', () => {
    expect(recognizeFace({ width: 0, height: 0, data: new Uint8ClampedArray() })).toEqual(Array(9).fill(unknown))
    for (const color of [[18, 10, 5], [255, 255, 255, 0], [235, 0, 255]]) {
      expect(scan(() => color)).toEqual(Array(9).fill(unknown))
    }
    for (const color of [[255, 255, 255], [150, 150, 150], rgb('F')]) {
      expect(scan(() => color).every(cell => cell.uncertain)).toBe(true)
    }
    const stripes = scan((_, x) => Math.min(x, 1 - x) < 0.05 ? [10, 10, 10] : rgb('U'))
    expect(stripes.every(cell => cell.uncertain)).toBe(true)
  })

  it('红黄各半不判成橙色，轻度混色保留候选，中心被遮挡时不补色', () => {
    const cells = scan((i, x) => {
      if (i === 0) return rgb(x < 0.5 ? 'R' : 'D')
      if (i === 1) return rgb(x < 0.57 ? 'B' : 'F')
      if (i === 4) return [5, 5, 5]
      if (i === 5 && x < 0.44) return [255, 255, 255]
      return rgb(stickers[i])
    })
    expect(cells[0]).toEqual(unknown)
    expect(cells[1]).toEqual({ color: 'B', uncertain: true })
    expect(cells[4]).toEqual(unknown)
    expect(cells[5]).toEqual({ color: 'B', uncertain: true })
  })

  it('模糊过渡、色相边界与褪色的贴纸提示复核', () => {
    const cells = scan((i, x) => {
      if (i === 0) return [255, x * 255, 0]
      if (i === 1) return [255, 58, 0]
      if (i === 2) return [140, 180, 155]
      return rgb(stickers[i])
    })
    expect(cells.slice(0, 3).every(cell => cell.uncertain)).toBe(true)
    expect(cells.slice(3)).toEqual(expected.slice(3))
  })
})
