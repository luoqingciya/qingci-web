import { effectScope, nextTick, type EffectScope } from 'vue'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { blank } from './model'
import { useCube } from './useCube'
import { usePaintStroke } from './usePaintStroke'

let scope: EffectScope
afterEach(() => {
  scope.stop()
  vi.unstubAllGlobals()
})

function setup() {
  scope = effectScope()
  // 三个相邻格各宽 30px。仅发送起点和终点，模拟快速滑动。
  const surface = {
    contains: () => true, setPointerCapture: vi.fn(), hasPointerCapture: () => true,
    releasePointerCapture: vi.fn(),
  }
  class Tile {
    constructor(readonly index: number) {}
    closest(selector: string) { return selector === '[data-paint]' ? surface : this }
    getAttribute() { return String(this.index) }
  }
  const tile = (x: number) => new Tile(18 + Math.floor(x / 30))
  const point = (type: string, x: number, id = 1) => ({
    type, target: tile(x), pointerId: id, isPrimary: true, button: 0, clientX: x, clientY: 5,
    stopPropagation: vi.fn(),
  } as unknown as PointerEvent)
  const storage = { getItem: () => JSON.stringify({ input: blank }), setItem: vi.fn() }
  vi.stubGlobal('localStorage', storage)
  vi.stubGlobal('Element', Tile)
  vi.stubGlobal('window', Object.assign(new EventTarget(), { clearTimeout }))
  vi.stubGlobal('document', Object.assign(new EventTarget(), { elementFromPoint: tile }))
  const cube = scope.run(useCube)!
  const events = scope.run(() => usePaintStroke(cube))!
  return {
    cube, storage,
    down: (x: number) => events.onPointerdownCapture(point('pointerdown', x)),
    move: (x: number, id = 1) => events.onPointermove(point('pointermove', x, id)),
    up: (x: number) => events.onPointerup(point('pointerup', x)),
    cancel: () => events.onPointercancel(point('pointercancel', 0)),
  }
}

describe('魔方连续填色', () => {
  it('快速往返补齐中间格，松手前只预览，整笔只存一次并能撤销和重做', async () => {
    const { cube, down, move, up, storage } = setup()
    down(15)
    move(75)
    expect(cube.state.slice(18, 21)).toBe('UUU')
    expect(cube.remaining).toBe(45)
    await nextTick()
    expect(storage.setItem).not.toHaveBeenCalled()
    up(15)
    await nextTick()
    expect(storage.setItem).toHaveBeenCalledTimes(1)
    expect(cube.undoStack).toHaveLength(1)
    cube.history(true)
    expect(cube.input).toBe(blank)
    cube.history(false)
    expect(cube.input.slice(18, 21)).toBe('UUU')
  })

  it('单点同色格擦除，拖动同色格保留起点，经过中心不修改中心色', () => {
    const { cube, down, up } = setup()
    down(105)
    up(105)
    down(105)
    up(165)
    expect(cube.input.slice(21, 24)).toBe('UFU')
    down(105)
    up(106)
    expect(cube.input.slice(21, 24)).toBe('?FU')
  })

  it('忽略其他指针，取消后不留下半笔或历史，计算期间不允许填色', () => {
    const { cube, down, move, up, cancel } = setup()
    down(15)
    move(75, 2)
    expect(cube.remaining).toBe(47)
    cancel()
    up(75)
    expect(cube.input).toBe(blank)
    expect(cube.undoStack).toHaveLength(0)
    cube.computing = true
    down(15)
    up(75)
    expect(cube.input).toBe(blank)
  })
})
