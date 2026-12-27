// 各面按正视时从左上到右下的顺序存储。侧面以 U 为上沿，U、D 面以上沿 B、F 为准。
export const FACES = ['U', 'R', 'F', 'D', 'L', 'B'] as const
export type Face = (typeof FACES)[number]
export const SOLVED = FACES.map(face => face.repeat(9)).join('')

const sides: Record<Face, string> = { U: '上', R: '右', F: '前', D: '下', L: '左', B: '后' }

// 一行对应同一块上的色贴。角块按同一绕向排列，合法转动只能循环移位，不能镜像。
const corners = [
  [8, 9, 20], [6, 18, 38], [0, 36, 47], [2, 45, 11],
  [29, 26, 15], [27, 44, 24], [33, 53, 42], [35, 17, 51],
]
const edges = [
  [5, 10], [7, 19], [3, 37], [1, 46],
  [32, 16], [28, 25], [30, 43], [34, 52],
  [23, 12], [21, 41], [50, 39], [48, 14],
]

function clockwise(face: Face): number[] {
  const offset = FACES.indexOf(face) * 9
  const turn = [2, 5, 8, 1, 4, 7, 0, 3, 6]
  const from = Array.from({ length: 54 }, (_, i) => i)
  for (const pieces of [corners, edges]) {
    for (const piece of pieces) {
      const i = piece.findIndex(sticker => SOLVED[sticker] === face)
      if (i === -1) continue
      const sticker = offset + turn[piece[i] - offset]
      const target = pieces.find(other => other.includes(sticker))!
      const j = target.indexOf(sticker)
      // 将相邻面的色贴跟随同一个角块或棱块一起转过去。
      for (let k = 0; k < piece.length; k++) {
        from[target[(j + k) % piece.length]] = piece[(i + k) % piece.length]
      }
    }
  }
  return from
}

const turns = new Map<string, number[]>()
for (const face of FACES) {
  const quarter = clockwise(face)
  const half = quarter.map(i => quarter[i])
  turns.set(face, quarter)
  turns.set(face + '2', half)
  turns.set(face + "'", quarter.map(i => half[i]))
}

// 直接置换贴纸，让预览和逐步回放无需在主线程初始化求解器。
export function applyMove(state: string, move: string): string {
  const from = turns.get(move)
  if (!from || state.length !== 54) throw new Error('魔方状态或转动记号有误')
  let result = ''
  for (const i of from) result += state[i]
  return result
}

// Worker 结果和本地进度都要按贴纸顺序重放核验。
export function verifiedSolution(state: string, moves: unknown): moves is string[] {
  return Array.isArray(moves) && moves.length > 0 && moves.length <= 100 &&
    moves.every(m => typeof m === 'string' && turns.has(m)) && moves.reduce(applyMove, state) === SOLVED
}

export function reverseMove(move: string): string {
  if (move.endsWith('2')) return move
  return move.length === 1 ? move + "'" : move[0]
}

export function scramble(): string {
  let state = SOLVED
  let lastAxis = -1
  for (let i = 0; i < 25; i++) {
    const faces = FACES.filter((_, index) => index % 3 !== lastAxis)
    const face = faces[Math.floor(Math.random() * faces.length)]
    const suffix = ['', '2', "'"][Math.floor(Math.random() * 3)]
    state = applyMove(state, face + suffix)
    lastAxis = FACES.indexOf(face) % 3
  }
  return state === SOLVED ? applyMove(state, 'R') : state
}

function checkPieces(state: string, pieces: number[][], kind: '角块' | '棱块'): number | string {
  const labels = pieces.map(piece => piece.map(i => SOLVED[i]).join(''))
  const order: number[] = []
  let orientation = 0
  let parity = 0
  for (const [pos, piece] of pieces.entries()) {
    const colors = piece.map(i => state[i]).join('')
    const location = [...labels[pos]].map(f => sides[f as Face]).join('')
    let index = -1
    for (let i = 0; i < piece.length; i++) {
      index = labels.indexOf(colors.slice(i) + colors.slice(0, i))
      if (index !== -1) {
        orientation += i
        break
      }
    }
    if (index === -1) return location + kind + '的颜色组合有误，请检查对应面的方向和颜色。'
    if (order.includes(index)) return location + kind + '与其他块重复，请核对颜色。'
    for (const previous of order) if (previous > index) parity ^= 1
    order.push(index)
  }
  if (orientation % pieces[0].length !== 0) {
    return kind === '角块'
      ? '角块扭转方向异常，请核对各面四个角的颜色。'
      : '棱块翻转方向异常，请核对各面边缘中间格的颜色。'
  }
  return parity
}

export function validateCube(state: string): string | null {
  if (state.length !== 54 || /[^URFDLB?]/.test(state)) return '魔方需要 6 面共 54 格，请检查输入。'
  if (state.includes('?')) return '请先填完六面的颜色。'
  if (FACES.some((face, index) => state[index * 9 + 4] !== face)) return '中心块位置不正确，请检查六面的顺序。'
  const stickers = [...state]
  if (FACES.some(face => stickers.filter(color => color === face).length !== 9)) {
    return '每种颜色都应有 9 格，请核对数量。'
  }
  const cornerParity = checkPieces(state, corners, '角块')
  if (typeof cornerParity === 'string') return cornerParity
  const edgeParity = checkPieces(state, edges, '棱块')
  if (typeof edgeParity === 'string') return edgeParity
  if (cornerParity !== edgeParity) return '角块和棱块位置无法匹配，请检查是否有两块录反。'
  return null
}
