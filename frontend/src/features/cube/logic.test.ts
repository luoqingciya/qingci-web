import { afterEach, describe, expect, it, vi } from 'vitest'
import { Cube, initSolver } from 'rubik-solver'
import { applyMove, FACES, reverseMove, scramble, SOLVED, validateCube } from './logic'
import { findOptions, findSolution } from './engine'
import { demo } from './model'
import { solveCube, solveOptions } from './solver'

function cycle(...indices: number[]): string {
  const result = [...SOLVED]
  indices.forEach((i, n) => { result[i] = SOLVED[indices[(n + 1) % indices.length]] })
  return result.join('')
}

function perform(moves: string): string {
  return moves.split(' ').reduce(applyMove, SOLVED)
}

describe('三阶魔方录入校验', () => {
  it('接受合法状态，检查缺色、计数、固定中心和未知符号', () => {
    expect(validateCube(SOLVED)).toBeNull()
    expect(validateCube('?' + SOLVED.slice(1))).toMatch(/填完/)
    expect(validateCube('L' + SOLVED.slice(1))).toMatch(/9 格/)
    expect(validateCube(cycle(4, 13))).toMatch(/中心/)
    expect(validateCube(SOLVED.slice(1))).toMatch(/54/)
    expect(validateCube('-' + SOLVED.slice(1))).toMatch(/54/)
  })

  it('拒绝色数正确但不可能出现的棱块、镜像角块和重复块', () => {
    expect(validateCube(cycle(5, 28))).toMatch(/棱块/)
    expect(validateCube(cycle(9, 20))).toMatch(/角块/)
    expect(validateCube(cycle(10, 25))).toMatch(/重复/)
  })

  it('判断单棱翻转、单角扭转和奇偶性冲突', () => {
    expect(validateCube(cycle(5, 10))).toMatch(/翻转/)
    expect(validateCube(cycle(8, 9, 20))).toMatch(/扭转/)
    expect(validateCube(cycle(10, 19))).toMatch(/位置无法匹配/)
  })
})

describe('转动与复原', () => {
  it('六面转动、反向和半圈都符合求解器的面顺序', () => {
    initSolver()
    const state = perform("F R2 D U' L B")
    for (const face of FACES) {
      for (const move of [face, face + "'", face + '2']) {
        expect(applyMove(state, move)).toBe(Cube.fromString(state).move(move).asString())
        expect(applyMove(applyMove(state, move), reverseMove(move))).toBe(state)
      }
    }
    expect(() => applyMove(state, 'X')).toThrow()
    expect(() => applyMove(state, 'R3')).toThrow()
  }, 15000)

  it('打乱只产生可复原的非完成状态', () => {
    for (let i = 0; i < 20; i++) {
      const state = scramble()
      expect(state).not.toBe(SOLVED)
      expect(validateCube(state)).toBeNull()
    }
  })

  it('简单状态避免给出冗长公式', () => {
    expect(findSolution(perform("U'"))).toEqual(['U'])
    expect(findSolution(perform("R U R' U'"))).toEqual(['U', 'R', "U'", "R'"])
    expect(findOptions(perform("U'"))).toEqual([['U']])
    expect(findOptions(perform("R U R' U'"))).toEqual([['U', 'R', "U'", "R'"]])
  })

  it('示例与复杂打乱返回不同方案，按步数排序、逐步复原且不重复经过同一状态', () => {
    for (const state of [demo, perform("R2 B D2 U L' D F2 R' D B' U2 L D F2 R' F R' B2 U")]) {
      const original = findSolution(state)!
      const choices = findOptions(state)
      expect(choices).toHaveLength(3)
      expect(choices[0].length).toBeLessThanOrEqual(original.length)
      expect(new Set(choices.map(path => path.join(' '))).size).toBe(choices.length)
      if (state !== demo) expect(new Set(choices.map(path => path[0][0])).size).toBeGreaterThan(1)
      for (const [i, path] of choices.entries()) {
        if (i > 0) expect(path.length).toBeGreaterThanOrEqual(choices[i - 1].length)
        const seen = new Set([state])
        let current = state
        for (const [step, move] of path.entries()) {
          if (step > 0) expect(move[0]).not.toBe(path[step - 1][0])
          current = applyMove(current, move)
          expect(seen.has(current)).toBe(false)
          seen.add(current)
        }
        expect(current).toBe(SOLVED)
      }
    }
  }, 15000)

  it('用收尾短解替换两阶段算法的绕路', () => {
    const state = perform("R U R' U' R U R' U'")
    const [best] = findOptions(state)
    expect(best.length).toBeLessThanOrEqual(8)
    expect(best.length).toBeLessThan(findSolution(state)!.length)
    expect(best.reduce(applyMove, state)).toBe(SOLVED)
  }, 15000)

  it('只凭打乱后的贴纸复原多个复杂状态，包括所有棱块都翻转的情况', () => {
    for (const seq of [
      "U R2 F B R B2 R U2 L B2 R U' D' R2 F R' L B2 U2 F2",
      "L B2 U' R2 F R B2 L R' D' F B2 R2 D' B U' R2",
      "R2 B D2 U L' D F2 R' D B' U2 L D F2 R' F R' B2 U",
    ]) {
      const state = perform(seq)
      const moves = findSolution(state)
      expect(validateCube(state)).toBeNull()
      expect(moves).not.toBeNull()
      expect(moves!.reduce(applyMove, state)).toBe(SOLVED)
    }
  }, 15000)
})

describe('异步计算', () => {
  afterEach(() => {
    vi.unstubAllGlobals()
    vi.useRealTimers()
  })

  it('对已完成、错误或已取消的输入不启动 Worker', async () => {
    await expect(solveOptions(SOLVED)).resolves.toEqual([])
    await expect(solveCube(SOLVED)).resolves.toEqual([])
    await expect(solveCube(cycle(10, 19))).rejects.toThrow(/位置无法匹配/)
    await expect(solveCube(scramble(), AbortSignal.abort())).rejects.toMatchObject({ name: 'AbortError' })
  })

  it('逐一检查备选解，继续优化超时时保留已验证方案，取消仍立即中断', async () => {
    const stop = vi.fn()
    class FakeWorker {
      terminate = stop
      onmessage!: (event: { data: { paths: string[][]; pending?: boolean } }) => void
      postMessage(state: string) {
        const data = state === perform('R')
          ? { paths: [["R'"], ['F']] }
          : { paths: [["U'"]], pending: true }
        this.onmessage({ data })
      }
    }
    vi.stubGlobal('Worker', FakeWorker)
    vi.useFakeTimers()
    await expect(solveOptions(perform('R'))).rejects.toThrow(/验证/)
    const task = solveOptions(perform('U'))
    vi.advanceTimersByTime(501)
    await expect(task).resolves.toEqual([["U'"]])
    const abort = new AbortController()
    const cancelled = solveOptions(perform('U'), abort.signal)
    abort.abort()
    await expect(cancelled).rejects.toMatchObject({ name: 'AbortError' })
    expect(stop).toHaveBeenCalledTimes(3)
    expect(vi.getTimerCount()).toBe(0)
  })

  it('拒绝错误步骤，并在计算结束、取消和超时时释放线程', async () => {
    const stop = vi.fn()
    class FakeWorker {
      terminate = stop
      onmessage!: (event: { data: string[] }) => void
      postMessage(state: string) {
        if (state === perform('R')) this.onmessage({ data: ['R'] })
      }
    }
    vi.stubGlobal('Worker', FakeWorker)
    vi.useFakeTimers()
    await expect(solveCube(perform('R'))).rejects.toThrow(/验证/)
    const abort = new AbortController()
    const task = solveCube(perform('U'), abort.signal)
    abort.abort()
    await expect(task).rejects.toMatchObject({ name: 'AbortError' })
    const timeout = solveCube(perform('D'))
    vi.advanceTimersByTime(30001)
    await expect(timeout).rejects.toThrow(/超时/)
    expect(stop).toHaveBeenCalledTimes(3)
    expect(vi.getTimerCount()).toBe(0)
  })
})
