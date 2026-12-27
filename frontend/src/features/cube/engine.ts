import { Cube, solve } from 'rubik-solver'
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

function shortSolution(state: string): string[] | null {
  const goals = new Map<string, string[]>()
  for (const [key, path] of nearby(SOLVED)) {
    if (path.length < (goals.get(key)?.length ?? Infinity)) goals.set(key, path)
  }
  let best: string[] | null = null
  for (const [key, path] of nearby(state)) {
    const suffix = goals.get(key)
    if (suffix && path.length + suffix.length < (best?.length ?? Infinity)) {
      best = path.concat(suffix.map(reverseMove).reverse())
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
