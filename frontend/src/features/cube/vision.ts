import { FACES, type Face } from './logic'

export interface CellReading {
  color: Face | '?'
  uncertain: boolean
}

type Frame = Pick<ImageData, 'width' | 'height' | 'data'>

// HSV 色相边界附近保留候选色，降低置信度，尤其是红、橙、黄之间。
function classify(r: number, g: number, b: number): { color: Face, uncertain: boolean } | undefined {
  const value = Math.max(r, g, b)
  const chroma = value - Math.min(r, g, b)
  if (value < 40) return
  const saturation = chroma / value
  if (saturation < 0.22) {
    if (value < 90) return
    return { color: 'U', uncertain: value < 130 || saturation > 0.16 }
  }

  const sector = value === r ? (g - b) / chroma
    : value === g ? (b - r) / chroma + 2 : (r - g) / chroma + 4
  const hue = (sector * 60 + 360) % 360
  const weak = value < 65 || saturation < 0.38
  if (hue < 14 || hue >= 330) return { color: 'R', uncertain: weak || (hue > 10 && hue < 344) }
  if (hue < 38) return { color: 'L', uncertain: weak || hue < 17 || hue > 35 }
  if (hue < 76) return { color: 'D', uncertain: weak || hue < 42 || hue > 69 }
  if (hue < 180) return { color: 'F', uncertain: weak || hue < 84 || hue > 166 }
  if (hue < 265) return { color: 'B', uncertain: weak || hue < 193 || hue > 250 }
}

// 只取每格中间一半，逐点投票，避免把反光、暗角或混色平均成另一种颜色。
function readCell({ width, height, data }: Frame, index: number): CellReading {
  const votes = { U: 0, R: 0, F: 0, D: 0, L: 0, B: 0 }
  const strong = { ...votes }
  const size = 16
  const coordinate = (cell: number, step: number, length: number) =>
    Math.floor((cell + 0.25 + (step + 0.5) / (2 * size)) * length / 3)
  for (let j = 0; j < size; j++) {
    const y = coordinate(Math.floor(index / 3), j, height)
    for (let i = 0; i < size; i++) {
      const x = coordinate(index % 3, i, width)
      const p = (y * width + x) * 4
      if (data[p + 3] < 200) continue
      const sample = classify(data[p], data[p + 1], data[p + 2])
      if (!sample) continue
      votes[sample.color]++
      if (!sample.uncertain) strong[sample.color]++
    }
  }
  const total = size * size
  const best = FACES.find(face => votes[face] > total / 2)
  if (!best) return { color: '?', uncertain: true }
  return { color: best, uncertain: votes[best] < total * 0.8 || strong[best] < total * 0.55 }
}

// 九格同色时检查格缝与贴纸的反差，避免将白墙等空画面当作已复原的一面。
function hasSeams({ width, height, data }: Frame): boolean {
  const offset = (x: number, y: number) => 4 * (Math.floor(y * height / 3) * width + Math.floor(x * width / 3))
  let count = 0
  for (const seam of [1, 2]) {
    for (const center of [0.5, 1.5, 2.5]) {
      for (const horizontal of [false, true]) {
        const at = (v: number) => horizontal ? offset(center, v) : offset(v, center)
        const p = at(seam)
        const q = at(seam - 0.25)
        if ([0, 1, 2].some(c => Math.abs(data[p + c] - data[q + c]) > 30)) count++
      }
    }
  }
  return count >= 4
}

/** 传入已正对三阶魔方一面的 RGBA 图像，按从左到右、从上到下返回九格（含中心）。 */
export function recognizeFace(image: Frame): CellReading[] {
  if (image.width < 3 || image.height < 3 || image.data.length < image.width * image.height * 4) {
    return Array.from({ length: 9 }, () => ({ color: '?', uncertain: true }))
  }
  const cells = Array.from({ length: 9 }, (_, i) => readCell(image, i))
  if (cells.every(cell => cell.color === cells[0].color) && !hasSeams(image)) {
    for (const cell of cells) cell.uncertain = true
  }
  return cells
}
