import { applyMove, FACES, SOLVED, verifiedSolution, type Face } from './logic'

// 白顶绿前的常用配色。每一面的坐标均以正对该面观察为准。
export const faces: Record<Face, { side: string; color: string; top: Face }> = {
  F: { side: '前', color: '绿', top: 'U' },
  R: { side: '右', color: '红', top: 'U' },
  B: { side: '后', color: '蓝', top: 'U' },
  L: { side: '左', color: '橙', top: 'U' },
  U: { side: '上', color: '白', top: 'B' },
  D: { side: '下', color: '黄', top: 'F' },
}

export const colors: Record<string, string> = {
  U: '#f3f3e9', R: '#ed5355', F: '#29bd8b', D: '#ffda53', L: '#ff953e', B: '#498cf6', '?': '#404656',
}
export const faceOrder: Face[] = ['F', 'R', 'B', 'L', 'U', 'D']
export const palette: Face[] = ['U', 'D', 'R', 'L', 'F', 'B']
export const blank = FACES.map(face => '????' + face + '????').join('')
export const demo = ['B', 'U', "F'", 'L2', 'D', 'R'].reduce(applyMove, SOLVED)

export function stickerName(value: string): string {
  return value === '?' ? '未填' : faces[value as Face].color + '色'
}

export function fromAlgorithm(input: string): string | null {
  const text = input.trim().replace(/[’′]/g, "'")
  if (!text || text.length > 500 || !/^(?:[URFDLB]['2]?\s*)+$/.test(text)) return null
  return text.match(/[URFDLB]['2]?/g)!.reduce(applyMove, SOLVED)
}

export function describeMove(move: string) {
  const { color, side } = faces[move[0] as Face]
  const turn = move.endsWith('2') ? '转动 180°' : move.endsWith("'") ? '逆时针转 90°' : '顺时针转 90°'
  return `${side}面（${color}色中心）${turn}`
}

export function framesFrom(input: string, moves: string[]) {
  const frames = [input]
  for (const move of moves) frames.push(applyMove(frames.at(-1)!, move))
  return frames
}

export interface Progress {
  input: string
  moves: string[]
  solutions?: string[][]
  step: number
}

// 缓存只存输入和已核验的解法，不保存 Worker 或动画中间状态。
export function readProgress(raw: string | null): Progress {
  const fallback = { input: demo, moves: [], step: 0 }
  try {
    if (!raw) return fallback
    const { input, moves, step, solutions } = JSON.parse(raw)
    if (typeof input !== 'string' || !/^[URFDLB?]{54}$/.test(input) ||
        FACES.some((face, i) => input[9 * i + 4] !== face)) return fallback
    if (verifiedSolution(input, moves) && Number.isInteger(step) && step >= 0 && step <= moves.length) {
      // 兼容旧版进度。其他方案损坏时也保留当前已核验的步骤。
      if (Array.isArray(solutions) && solutions.length >= 2 && solutions.length <= 3 &&
          solutions.every(s => verifiedSolution(input, s))) {
        const keys = new Set(solutions.map(s => s.join(' ')))
        if (keys.size === solutions.length && keys.has(moves.join(' '))) return { input, moves, step, solutions }
      }
      return { input, moves, step }
    }
    return { input, moves: [], step: 0 }
  } catch {
    return fallback
  }
}
