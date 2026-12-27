import { FACES, type Face } from './logic'

export interface CellReading {
  color: Face | '?'
  uncertain: boolean
}

type Frame = Pick<ImageData, 'width' | 'height' | 'data'>
type Axis = { start: number; pitch: number; detected: boolean }

// HSV 色相边界附近保留候选色，降低置信度，尤其是红、橙、黄之间。
function classify(r: number, g: number, b: number): { color: Face, uncertain: boolean } | undefined {
  const value = Math.max(r, g, b)
  const chroma = value - Math.min(r, g, b)
  if (value < 40) return
  const saturation = chroma / value
  // 手机的自动白平衡会把白块拍成浅青或暖白。两条高亮通道接近，
  // 且第三条仍足够亮时，微小的通道差不适合用色相判断蓝、绿。
  const tintedWhite = saturation <= 0.3 && g >= value * 0.9 && b >= value * 0.92
  if (saturation < 0.22 || tintedWhite) {
    if (value < 90) return
    return { color: 'U', uncertain: value < 130 || saturation > (tintedWhite ? 0.27 : 0.16) }
  }

  const sector = value === r ? (g - b) / chroma
    : value === g ? (b - r) / chroma + 2 : (r - g) / chroma + 4
  const hue = (sector * 60 + 360) % 360
  const weak = value < 65 || saturation < 0.38
  if (hue < 13 || hue >= 330) return { color: 'R', uncertain: weak || (hue > 10 && hue < 344) }
  if (hue < 38) return { color: 'L', uncertain: weak || hue < 15 || hue > 35 }
  // 实物常用偏绿的荧光黄。只对饱和度高的贴纸放宽范围，暗处保留候选并提示复核。
  const fluorescent = saturation >= 0.65
  if (hue < (fluorescent ? 86 : 76)) {
    return { color: 'D', uncertain: weak || hue < 42 || hue > (fluorescent && value >= 110 ? 82 : 69) }
  }
  if (hue < 180) return { color: 'F', uncertain: weak || hue < 90 || hue > 166 }
  if (hue < 265) return { color: 'B', uncertain: weak || hue < 193 || hue > 250 }
}

// 沿一个轴找两条格缝。要求多个截面都比两侧暗，避免把单个深色贴纸当作格缝。
// 无黑边、遮挡或偏移过大时，仍按原始取景框取样。
function grid({ width, height, data }: Frame, vertical: boolean): Axis {
  const length = vertical ? height : width
  const across = vertical ? width : height
  const unit = length / 3
  const distance = Math.floor(unit * 0.28)
  function brightness(pos: number, cross: number) {
    const p = 4 * (vertical ? pos * width + cross : cross * width + pos)
    return data[p + 3] < 200 ? NaN : Math.max(data[p], data[p + 1], data[p + 2])
  }
  function seam(n: number) {
    let sum = 0
    let weight = 0
    const center = Math.round(n * unit)
    for (let pos = center - distance; pos <= center + distance; pos++) {
      let hits = 0
      for (let i = 0; i < 24; i++) {
        const cross = Math.floor((i + 0.5) * across / 24)
        const sides = Math.min(brightness(pos - distance, cross), brightness(pos + distance, cross))
        if (sides - brightness(pos, cross) > 45) hits++
      }
      if (hits >= 12) {
        sum += (pos + 0.5) * hits
        weight += hits
      }
    }
    return weight ? sum / weight : 0
  }
  const a = seam(1)
  const b = seam(2)
  const pitch = b - a
  if (!a || !b || pitch < unit * 0.78 || pitch > unit * 1.16 ||
      a - 0.75 * pitch < 0 || b + 0.75 * pitch > length) {
    return { start: 0, pitch: unit, detected: false }
  }
  return { start: a - pitch, pitch, detected: true }
}

// 只取每格中间一半，逐点投票，避免把反光、暗角或混色平均成另一种颜色。
function readCell({ width, data }: Frame, index: number, cols: Axis, rows: Axis): CellReading {
  const votes = { U: 0, R: 0, F: 0, D: 0, L: 0, B: 0 }
  const strong = { ...votes }
  const size = 16
  let glare = 0
  const coordinate = (cell: number, step: number, axis: Axis) =>
    Math.floor(axis.start + (cell + 0.25 + (step + 0.5) / (2 * size)) * axis.pitch)
  for (let j = 0; j < size; j++) {
    const y = coordinate(Math.floor(index / 3), j, rows)
    for (let i = 0; i < size; i++) {
      const x = coordinate(index % 3, i, cols)
      const p = (y * width + x) * 4
      if (data[p + 3] < 200) continue
      const sample = classify(data[p], data[p + 1], data[p + 2])
      if (!sample) continue
      if (Math.min(data[p], data[p + 1], data[p + 2]) >= 235) glare++
      votes[sample.color]++
      if (!sample.uncertain) strong[sample.color]++
    }
  }
  const total = size * size
  const best = FACES.find(face => votes[face] > total / 2)
  if (!best) return { color: '?', uncertain: true }
  // 高光只影响置信度，不能把少数彩色像素提升成多数。
  const support = best === 'U' || glare > total / 3 ? total : total - glare
  return { color: best, uncertain: votes[best] < support * 0.8 || strong[best] < total * 0.55 }
}

/** 传入已正对三阶魔方一面的 RGBA 图像，按从左到右、从上到下返回九格（含中心）。 */
export function recognizeFace(image: Frame): CellReading[] {
  if (image.width < 3 || image.height < 3 || image.data.length < image.width * image.height * 4) {
    return Array.from({ length: 9 }, () => ({ color: '?', uncertain: true }))
  }
  const cols = grid(image, false)
  const rows = grid(image, true)
  const cells = Array.from({ length: 9 }, (_, i) => readCell(image, i, cols, rows))
  if ((!cols.detected || !rows.detected) && cells.every(cell => cell.color === cells[0].color)) {
    for (const cell of cells) cell.uncertain = true
  }
  return cells
}
