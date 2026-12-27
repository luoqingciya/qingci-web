import { describe, expect, it } from 'vitest'
import { applyMove, FACES } from './logic'
import { projectCube } from './stage'

// 使用两组相对的视角，检查每个贴纸在动画结束时的屏幕坐标。
const angles = [[-0.65, -0.48], [Math.PI - 0.65, 0.48]]
const marked = Array.from({ length: 54 }, (_, i) => String.fromCharCode(65 + i)).join('')

function positions(state: string, move: string, progress: number) {
  const result = new Map<string, number[]>()
  for (const [view, [yaw, pitch]] of angles.entries()) {
    for (const panel of projectCube(yaw, pitch, move, progress)) {
      if (panel.inside) continue
      const [a, b, c, d, e, f] = panel.transform.slice(7, -1).split(' ').map(Number)
      for (const { x, y, id } of panel.tiles) {
        const index = panel.face * 9 + id
        result.set(state[index], [view, a * x + c * y + e, b * x + d * y + f].map(t => +t.toFixed(5)))
      }
    }
  }
  expect(result.size).toBe(54)
  return result
}

describe('三阶魔方动画', () => {
  it.each(FACES)('%s 面顺时针、逆时针和半圈的终点匹配求解器', face => {
    for (const move of [face, face + "'", face + '2']) {
      expect(positions(marked, move, 0)).toEqual(positions(marked, '', 0))
      expect(positions(marked, move, 1)).toEqual(positions(applyMove(marked, move), '', 0))
    }
  })
  it.each(FACES)('高亮 %s 面涉及的整层及四条侧边', face => {
    const highlighted = angles.flatMap(([yaw, pitch]) => projectCube(yaw, pitch, '', 0, face))
      .filter(panel => panel.highlighted)
      .flatMap(panel => panel.tiles.map(tile => panel.face * 9 + tile.id))
    expect(highlighted).toHaveLength(21)
    const moved = applyMove(marked, face)
    const center = FACES.indexOf(face) * 9 + 4
    for (const index of highlighted) expect(index === center || moved[index] !== marked[index]).toBe(true)
  })
})
