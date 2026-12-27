import { describe, expect, it } from 'vitest'
import { FACES, SOLVED, applyMove, validateCube } from './logic'
import { blank, demo, describeMove, faces, framesFrom, fromAlgorithm, readProgress } from './model'

describe('魔方录入与复原步骤', () => {
  it('初始示例可解，清空后保留六个固定中心和各面朝向', () => {
    expect(validateCube(demo)).toBeNull()
    expect(demo).not.toBe(SOLVED)
    expect(blank.match(/\?/g)).toHaveLength(48)
    expect(FACES.map((_, i) => blank[9 * i + 4])).toEqual(FACES)
    expect(FACES.map(f => faces[f].top)).toEqual(['B', 'U', 'U', 'F', 'U', 'U'])
  })

  it('允许连写、空白与常见撇号，拒绝部分匹配和超长输入', () => {
    const expected = ['R', 'F2', "L'", "B'"].reduce(applyMove, SOLVED)
    expect(fromAlgorithm(" R F2 L' B' ")).toBe(expected)
    expect(fromAlgorithm('RF2\nL′B’')).toBe(expected)
    for (const text of ['', '   ', 'R3', 'F2′', 'r', "R' U x", 'U!B', 'R'.repeat(501)]) {
      expect(fromAlgorithm(text)).toBeNull()
    }
  })

  it('按完成的步数索引每一帧，转动提示与方向一致', () => {
    const input = fromAlgorithm('U D2')!
    expect(framesFrom(input, ['D2', "U'"])).toEqual([input, applyMove(SOLVED, 'U'), SOLVED])
    expect(describeMove('F')).toBe('前面（绿色中心）顺时针转 90°')
    expect(describeMove("L'")).toContain('逆时针')
    expect(describeMove('D2')).toContain('180°')
  })
})

describe('魔方进度恢复', () => {
  const input = applyMove(SOLVED, 'B')
  const valid = { input, moves: ["B'"], step: 1 }
  const restore = (patch: object) => readProgress(JSON.stringify({ ...valid, ...patch }))

  it('保留部分填色和经重放核验的步骤', () => {
    expect(restore({})).toEqual(valid)
    expect(restore({ step: 0 })).toEqual({ ...valid, step: 0 })
    expect(restore({ input: blank })).toEqual({ input: blank, moves: [], step: 0 })
  })

  it('保留原始颜色，丢弃无效公式和越界进度', () => {
    for (const patch of [{ step: -1 }, { step: 2 }, { step: 0.5 }, { moves: ['B'] }, { moves: ['X'] }, { moves: [null] }]) {
      expect(restore(patch)).toEqual({ input, moves: [], step: 0 })
    }
  })

  it('保留已选方案和合法备选，丢弃重复、不能复原或缺少当前步骤的方案组', () => {
    const alt = ['B', 'B2']
    const solutions = [alt, valid.moves]
    expect(restore({ solutions })).toEqual({ ...valid, solutions })
    for (const invalid of [[alt, alt], [valid.moves, ['F']], [valid.moves, null],
      [valid.moves, valid.moves], [alt, ['B2', 'B']], [...solutions, ['B2', 'B'], ['B', 'B', 'B']]]) {
      expect(restore({ solutions: invalid })).toEqual(valid)
    }
  })

  it('损坏的存储、无效字符或中心异常回退到示例', () => {
    const fallback = { input: demo, moves: [], step: 0 }
    for (const raw of [null, '{', 'null', '[]']) expect(readProgress(raw)).toEqual(fallback)
    for (const state of [blank.slice(1), 'x' + blank.slice(1), '?'.repeat(54)]) {
      expect(restore({ input: state })).toEqual(fallback)
    }
  })
})
