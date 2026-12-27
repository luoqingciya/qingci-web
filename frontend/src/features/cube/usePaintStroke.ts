import { onScopeDispose } from 'vue'
import { FACES } from './logic'
import type { CubeSession } from './useCube'

function stickerAt(target: EventTarget | null, surface: Element) {
  if (!(target instanceof Element)) return
  const tile = target.closest('[data-sticker], [data-index]')
  if (!tile || !surface.contains(tile)) return
  const index = Number(tile.getAttribute('data-sticker') ?? tile.getAttribute('data-index'))
  if (Number.isInteger(index) && index >= 0 && index < 54) return index
}

// 捕获后 event.target 始终是同一个容器。沿两次采样间的路径命中实际格子，
// 这样快速划过小格也能填满，同一套逻辑可用于平面按钮和投影后的 SVG。
function trace(from: PointerEvent, to: PointerEvent, surface: Element, visit: (i: number) => void) {
  const dx = to.clientX - from.clientX
  const dy = to.clientY - from.clientY
  const count = Math.min(256, Math.ceil(Math.hypot(dx, dy) / 5))
  for (let n = 1; n <= count; n++) {
    const x = from.clientX + dx * n / count
    const y = from.clientY + dy * n / count
    const index = stickerAt(document.elementFromPoint(x, y), surface)
    if (index !== undefined) visit(index)
  }
}

export function usePaintStroke(cube: CubeSession) {
  let stroke: {
    surface: Element
    start: PointerEvent
    last: PointerEvent
    first: number
    color: string
    moved: boolean
  } | undefined

  function cancel() {
    if (!stroke) return
    const { surface, start } = stroke
    stroke = undefined
    cube.draft = ''
    if (surface.hasPointerCapture(start.pointerId)) surface.releasePointerCapture(start.pointerId)
    window.removeEventListener('blur', cancel)
  }
  onScopeDispose(cancel)

  function visit(index: number) {
    if (!stroke) return
    if (index !== stroke.first) stroke.moved = true
    if (index % 9 === 4) return
    cube.face = FACES[Math.floor(index / 9)]
    if (cube.draft[index] === stroke.color) return
    cube.draft = cube.draft.slice(0, index) + stroke.color + cube.draft.slice(index + 1)
  }

  function start(event: PointerEvent) {
    if (stroke || cube.computing || cube.moves.length || !event.isPrimary || event.button !== 0) return
    const surface = event.target instanceof Element && event.target.closest('[data-paint]')
    if (!surface) return
    const first = stickerAt(event.target, surface)
    if (first === undefined) return
    // 在立体画笔模式拦截贴纸手势，空白处仍交给视角旋转。
    event.stopPropagation()
    surface.setPointerCapture(event.pointerId)
    stroke = { surface, start: event, last: event, first, color: cube.brush, moved: false }
    cube.draft = cube.input
    visit(first)
    window.addEventListener('blur', cancel)
  }

  function move(event: PointerEvent) {
    if (!stroke || event.pointerId !== stroke.start.pointerId) return
    const { start, surface } = stroke
    if (Math.hypot(event.clientX - start.clientX, event.clientY - start.clientY) > 6) stroke.moved = true
    trace(stroke.last, event, surface, visit)
    stroke.last = event
  }

  function finish(event: PointerEvent) {
    if (!stroke || event.pointerId !== stroke.start.pointerId) return
    if (event.type !== 'pointerup') return cancel()
    move(event)
    const { first, moved } = stroke
    const result = cube.draft
    cancel()
    if (moved) cube.edit(result)
    else cube.paint(first)
  }

  // 快速滑动松手后，移动浏览器可能将下一次点击用来停止惯性滚动。
  function preventScroll(event: TouchEvent) {
    if (stroke && event.cancelable) event.preventDefault()
  }

  return {
    onPointerdownCapture: start,
    onPointermove: move,
    onPointerup: finish,
    onPointercancel: finish,
    onLostpointercapture: finish,
    onTouchmove: preventScroll,
  }
}
