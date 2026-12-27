import { describe, expect, it } from 'vitest'
import { recognizeFace } from './vision'

type RGB = [number, number, number]

// 合成 96 × 96 的取景画面，带黑色格缝、位置偏移和独立通道噪声。
function scan(stickers: RGB[], glareCell?: number, dx = 6, dy = -4) {
  const size = 32
  const width = size * 3
  const data = new Uint8ClampedArray(width * width * 4)
  for (let i = 0; i < width * width; i++) {
    const x = i % width - dx
    const y = Math.floor(i / width) - dy
    const u = x % size
    const v = y % size
    const cell = Math.floor(y / size) * 3 + Math.floor(x / size)
    let rgb: RGB = [10, 10, 10]
    if (x < width && y < width && u >= 2 && u < size - 2 && v >= 2 && v < size - 2) {
      rgb = cell === glareCell && Math.hypot(u - 13, v - 19) < 4.5
        ? [255, 255, 255] : stickers[cell]
    }
    data.set([rgb[0] + i % 7 - 3, rgb[1] + i % 5 - 2, rgb[2] + i % 3 - 1, 255], i * 4)
  }
  return recognizeFace({ width, height: width, data })
}

const confirmed = (colors: string) => [...colors].map(color => ({ color, uncertain: false }))

describe('魔方手机取景', () => {
  it('冷光下识别偏青白、橙色、荧光黄和带局部反光的绿色', () => {
    const cells = scan([
      [196, 246, 255], [255, 121, 72], [0, 230, 100],
      [215, 255, 0], [0, 226, 104], [212, 252, 255],
      [0, 220, 98], [194, 244, 0], [0, 230, 100],
    ], 8)
    expect(cells).toEqual(confirmed('ULFDFUFDF'))
  })

  it('亮蓝、红色和黄绿色的贴纸仍可与偏青白、橙色和荧光黄区分', () => {
    const cells = scan([
      [88, 190, 252], [245, 48, 47], [112, 235, 28],
      [239, 245, 250], [38, 110, 231], [255, 143, 32],
      [211, 20, 38], [231, 236, 25], [0, 211, 138],
    ])
    expect(cells).toEqual(confirmed('BRFUBLRDF'))
  })

  it('从格缝补偿接近四分之一格的偏移，阴影中的白色和荧光黄仍能识别', () => {
    const stickers: RGB[] = [
      [119, 151, 153], [110, 149, 4], [21, 58, 142],
      [181, 22, 26], [12, 152, 75], [185, 88, 10],
      [39, 92, 216], [238, 64, 64], [230, 230, 215],
    ]
    for (const [dx, dy] of [[-8, 8], [8, -8], [0, 0]]) {
      expect(scan(stickers, undefined, dx, dy)).toEqual(confirmed('UDBRFLBRU'))
    }
  })
})
