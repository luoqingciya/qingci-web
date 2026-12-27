import { Cube, initSolver, solve } from 'rubik-solver'
import { applyMove, FACES, reverseMove, SOLVED } from './logic'

const moves = FACES.flatMap(f => [f, f + "'", f + '2'])

// 两阶段算法对接近完成的魔方可能绕远路。两头各找三步，常见短公式就能直接解出。
function* nearby(state: string, path: string[] = []): Generator<[string, string[]]> {
  yield [state, path]
  if (path.length === 3) return
  for (const move of moves) {
    if (path.at(-1)?.[0] !== move[0]) {
      yield* nearby(applyMove(state, move), [...path, move])
    }
  }
}

const goals = new Map<string, string[]>()
for (const [key, path] of nearby(SOLVED)) {
  if (path.length < (goals.get(key)?.length ?? Infinity)) goals.set(key, path.map(reverseMove).reverse())
}

function shortSolution(state: string): string[] | null {
  let best: string[] | null = null
  for (const [key, path] of nearby(state)) {
    const suffix = goals.get(key)
    if (suffix && path.length + suffix.length < (best?.length ?? Infinity)) {
      best = path.concat(suffix)
    }
  }
  return best
}

// 只由 Worker 和单元测试引入此模块。首次调用 solve 时会在工作线程中建立剪枝表。
export function findSolution(state: string): string[] | null {
  const short = shortSolution(state)
  if (short) return short
  const result = solve(Cube.fromString(state))
  return result ? result.trim().split(/\s+/) : null
}

const faces = FACES.join('')
const powers = ['', '2', "'"]

// 同轴的对面可以交换。统一成 U D、R L、F B 顺序，合并同面转动并去掉整圈。
function simplify(path: string[]): string[] {
  const result: string[] = []
  for (const move of path) {
    const side = faces.indexOf(move[0])
    const opposite = faces[(side + 3) % 6]
    const other = result.at(-1)?.[0] === opposite ? result.pop() : undefined
    let turns = powers.indexOf(move.slice(1)) + 1
    if (result.at(-1)?.[0] === move[0]) {
      turns = (turns + powers.indexOf(result.pop()!.slice(1)) + 1) % 4
    }
    if (other && side >= 3) result.push(other)
    if (turns) result.push(move[0] + powers[turns - 1])
    if (other && side < 3) result.push(other)
  }
  return result
}

// 删去绕一圈又回到同一状态的片段（包括提前复原后继续转动），再合并衔接处。
function compact(state: string, path: string[], bestLength: number): string[] {
  const moves = simplify(path)
  const states = [state]
  for (const [i, move] of moves.entries()) {
    const next = applyMove(states[i], move)
    const earlier = states.indexOf(next)
    if (earlier >= 0) return compact(state, moves.slice(0, earlier).concat(moves.slice(i + 1)), bestLength)
    // 两阶段搜索偶尔会在最后几步绕远路，复用三步表寻找更短的收尾。
    const tail = goals.get(next)
    if (tail && i + 1 + tail.length < Math.min(bestLength, moves.length)) {
      return compact(state, moves.slice(0, i + 1).concat(tail), bestLength)
    }
    states.push(next)
  }
  return states.at(-1) === SOLVED ? moves : []
}

const backOrDown = (path: string[]) => path.filter(m => m[0] === 'B' || m[0] === 'D').length
const halfTurns = (path: string[]) => path.filter(m => m.endsWith('2')).length
const byLength = (a: string[], b: string[]) =>
  a.length - b.length || backOrDown(a) - backOrDown(b) || halfTurns(a) - halfTurns(b)

// 始终保留最短路线。其余两席分别偏向少转背面/底面、少转半圈，优先不同起手。
function select(paths: string[][]): string[][] {
  const sorted = [...paths].sort(byLength)
  const chosen = [sorted.shift()!]
  for (const cost of [backOrDown, halfTurns]) {
    if (!sorted.length) break
    const score = (path: string[]) => 2 * path.length + cost(path)
      + (chosen.some(p => p[0][0] === path[0][0]) ? 3 : 0)
    sorted.sort((a, b) => score(a) - score(b) || byLength(a, b))
    chosen.push(sorted.shift()!)
  }
  return chosen.sort(byLength)
}

/** 在同一个 Worker 中复用剪枝表。每轮先送回可用解，更深搜索超时仍可显示之前的结果。 */
export function findOptions(state: string, report?: (paths: string[][]) => void): string[][] {
  const first = findSolution(state)
  if (!first?.length) return []
  const baseline = compact(state, first, first.length)
  if (!baseline.length) return []
  if (baseline.length <= 4) return [baseline]

  initSolver()
  const paths = [baseline]
  const seen = new Set([baseline.join(' ')])
  let best = [baseline]
  const deadline = performance.now() + 400
  report?.(best)

  // 已知解法的逆序逆转等价于原打乱。只改公式中的面名即可切换两阶段搜索的轴，
  // 无须重排贴纸。逆状态的解再反向一次也能还原原始状态。
  const solution = baseline.join(' ')
  const scramble = Cube.inverse(solution)
  for (const depth of [22, 21]) {
    for (const rotation of ['', 'x', 'z', "x'"]) {
      const rotated = Array.from(new Cube().move(rotation).center, i => faces[i]).join('')
      for (const inverse of [false, true]) {
        if (!rotation && !inverse && depth === 22) continue
        if (performance.now() >= deadline || (depth === 21 && best[0].length <= 20)) return best
        const source = (inverse ? solution : scramble).replace(/[URFDLB]/g, f => rotated[faces.indexOf(f)])
        const result = solve(new Cube().move(source), depth)
        if (!result) continue
        const original = result.replace(/[URFDLB]/g, f => faces[rotated.indexOf(f)])
        const path = compact(state, (inverse ? Cube.inverse(original) : original).split(' '), best[0].length)
        const key = path.join(' ')
        if (!path.length || seen.has(key)) continue
        seen.add(key)
        paths.push(path)
        best = select(paths)
        report?.(best)
      }
    }
  }
  return best
}
