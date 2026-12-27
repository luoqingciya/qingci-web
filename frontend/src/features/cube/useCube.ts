import { reactive, computed, onScopeDispose, ref, watch } from 'vue'
import { FACES, SOLVED, reverseMove, validateCube, type Face } from './logic'
import { framesFrom, readProgress } from './model'
import { solveOptions } from './solver'

const cacheKey = 'qingci:cube:v1'

export function useCube() {
  let saved = null
  try { saved = localStorage.getItem(cacheKey) } catch { /* 禁用存储时仍可使用 */ }
  const start = readProgress(saved)
  const input = ref(start.input)
  // 拖动时仅预览整笔颜色，松手才写入历史和本地存储。
  const draft = ref('')
  const visible = computed(() => draft.value || input.value)
  const solutions = ref(start.solutions ?? (start.moves.length ? [start.moves] : []))
  const selected = ref(start.solutions?.findIndex(s => s.join(' ') === start.moves.join(' ')) ?? 0)
  const moves = computed(() => solutions.value[selected.value] ?? [])
  const step = ref(start.step)
  const face = ref<Face>('F')
  const brush = ref<Face>('U')
  const undoStack = ref<string[]>([])
  const redoStack = ref<string[]>([])
  const computing = ref(false)
  const error = ref('')
  const playing = ref(false)
  const speed = ref(1)
  const direction = ref<-1 | 0 | 1>(0)
  const frames = computed(() => framesFrom(input.value, moves.value))
  const state = computed(() => moves.value.length ? frames.value[step.value] : visible.value)
  const finished = computed(() => moves.value.length > 0 && step.value === moves.value.length)
  const turning = computed(() => direction.value === 1 ? moves.value[step.value]
    : direction.value === -1 ? reverseMove(moves.value[step.value - 1]) : '')
  const remaining = computed(() => visible.value.split('?').length - 1)
  const counts = computed(() => Object.fromEntries(FACES.map(f => [f, visible.value.split(f).length - 1])))
  const duration = computed(() => Math.round(620 / speed.value))
  let pending: AbortController | undefined
  let timer: number | undefined

  watch([input, moves, step], () => {
    try {
      localStorage.setItem(cacheKey, JSON.stringify({
        input: input.value, moves: moves.value, step: step.value,
        solutions: solutions.value.length > 1 ? solutions.value : undefined,
      }))
    } catch { /* 隐私模式或存储已满 */ }
  })

  function edit(next: string, resetFace = false) {
    if (draft.value || computing.value || moves.value.length || input.value === next) return
    undoStack.value.push(input.value)
    if (undoStack.value.length > 120) undoStack.value.shift()
    redoStack.value = []
    input.value = next
    if (resetFace) face.value = 'F'
    error.value = ''
  }

  function paint(i: number) {
    if (draft.value || moves.value.length || computing.value) return
    face.value = FACES[Math.floor(i / 9)]
    if (i % 9 === 4) return
    const next = input.value[i] === brush.value ? '?' : brush.value
    edit(input.value.slice(0, i) + next + input.value.slice(i + 1))
  }

  function history(undo: boolean) {
    if (draft.value || moves.value.length || computing.value) return
    const previous = (undo ? undoStack : redoStack).value.pop()
    if (!previous) return
    const stack = undo ? redoStack : undoStack
    stack.value.push(input.value)
    input.value = previous
    error.value = ''
  }

  async function solve() {
    if (draft.value || computing.value || moves.value.length || input.value === SOLVED) return
    error.value = validateCube(input.value) ?? ''
    if (error.value) return
    pending = new AbortController()
    const { signal } = pending
    computing.value = true
    try {
      const result = await solveOptions(input.value, signal)
      if (!signal.aborted) solutions.value = result
    } catch (e) {
      if (!signal.aborted) error.value = e instanceof Error ? e.message : '求解失败，请重试。'
    } finally {
      computing.value = false
      pending = undefined
    }
  }

  function pause() {
    window.clearTimeout(timer)
    playing.value = false
  }

  function jump(index: number) {
    pause()
    direction.value = 0
    step.value = Math.min(Math.max(0, index), moves.value.length)
  }

  function rewind() {
    jump(0)
    solutions.value = []
    selected.value = 0
  }

  function selectSolution(index: number) {
    if (direction.value || !solutions.value[index] || selected.value === index) return
    jump(0)
    selected.value = index
  }

  function advance(delta: -1 | 1) {
    if (direction.value || !frames.value[step.value + delta]) return
    direction.value = delta
  }

  function landed() {
    if (!direction.value) return
    step.value += direction.value
    direction.value = 0
    if (finished.value) pause()
    if (playing.value) timer = window.setTimeout(() => advance(1), 800 / speed.value)
  }

  function togglePlay() {
    if (playing.value) return pause()
    if (direction.value) return
    if (finished.value) jump(0)
    playing.value = true
    advance(1)
  }

  function cancel() { pending?.abort() }
  function onVisibility() { if (document.hidden) pause() }
  document.addEventListener('visibilitychange', onVisibility)
  onScopeDispose(() => {
    document.removeEventListener('visibilitychange', onVisibility)
    pause()
    cancel()
  })

  return reactive({
    input: visible, draft, face, brush, state, computing, error, moves, step, finished, playing, speed, duration,
    remaining, counts, turning, undoStack, redoStack, solutions, selected, selectSolution,
    edit, paint, history, solve, cancel, pause, rewind, advance, togglePlay, jump, landed,
  })
}

export type CubeSession = ReturnType<typeof useCube>
