// 正交投影。坐标轴向右、向下、向观察者，转动角度以正对该面时的顺时针为正。
type Vec = [number, number, number]
const X: Vec = [1, 0, 0]
const Y: Vec = [0, 1, 0]
const Z: Vec = [0, 0, 1]
const left: Vec = [-1, 0, 0]
const up: Vec = [0, -1, 0]
const back: Vec = [0, 0, -1]

// 各面的外法线、从左到右、从上到下。顺序与 URFDLB 输入完全一致。
const frames: [Vec, Vec, Vec][] = [
  [up, X, Z], [X, back, Y], [Z, X, Y],
  [Y, X, back], [left, Z, Y], [back, left, Y],
]
const cells = Array.from({ length: 9 }, (_, id) => ({
  id, x: (id % 3) - 1, y: Math.floor(id / 3) - 1,
}))

function dot(a: Vec, b: Vec) {
  return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

function rotate([x, y, z]: Vec, axis: Vec, angle: number): Vec {
  const [u, v, w] = axis
  const c = Math.cos(angle)
  const s = Math.sin(angle)
  const t = (1 - c) * (u * x + v * y + w * z)
  return [
    x * c + (v * z - w * y) * s + u * t,
    y * c + (w * x - u * z) * s + v * t,
    z * c + (u * y - v * x) * s + w * t,
  ]
}

/** 把转动层和剩下两层视为两个实心长方体，沿切面由远到近绘制。 */
export function projectCube(yaw: number, pitch: number, move: string, progress: number, highlight = '') {
  const axis = frames['URFDLB'.indexOf((move || highlight)[0])]?.[0]
  const angle = !move ? 0 : progress * (Math.PI / 2) * (move[1] === "'" ? -1 : move[1] === '2' ? 2 : 1)
  const view = (v: Vec) => rotate(rotate(v, Y, yaw), X, pitch)
  const layers = !axis ? [false] : view(axis)[2] > 0 ? [false, true] : [true, false]
  const panels = []
  for (const moving of layers) {
    const project = (v: Vec) => view(moving ? rotate(v, axis, angle) : v)
    for (const [face, [normal, right, down]] of frames.entries()) {
      const [nx, ny, nz] = project(normal)
      if (nz <= 0.0001) continue
      const [a, b] = project(right)
      const [c, d] = project(down)
      const alignment = axis ? dot(normal, axis) : 0
      // 切面的两侧都需要封底，露出的内部没有彩色贴纸。
      const inside = alignment === (moving ? -1 : 1)
      const depth = inside ? (moving ? -0.5 : 0.5) : 1.5
      const tiles = !axis || alignment ? cells : cells.filter(({ x, y }) =>
        (x * dot(right, axis) + y * dot(down, axis) === 1) === moving,
      )
      const xs = tiles.map(tile => tile.x)
      const ys = tiles.map(tile => tile.y)
      panels.push({
        key: face + (moving ? 6 : 0), face, inside, tiles,
        highlighted: Boolean(highlight && moving && !inside),
        x: Math.min(...xs) - 0.5,
        y: Math.min(...ys) - 0.5,
        width: Math.max(...xs) - Math.min(...xs) + 1,
        height: Math.max(...ys) - Math.min(...ys) + 1,
        transform: `matrix(${a} ${b} ${c} ${d} ${nx * depth} ${ny * depth})`,
        shade: Math.max(0, 0.055 + 0.09 * nx + 0.1 * ny - 0.025 * nz),
      })
    }
  }
  return panels
}
