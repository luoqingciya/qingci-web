// 一发烟花的外层、内层和火星。金柳垂落较慢，牡丹的短尾在外环留下星点。
const palette = {
  willow: ['#ffb14d', '#ffe69d', '#fff3c4'],
  rose: ['#ff433b', '#ffad56', '#fff1b7'],
  ice: ['#8f9bff', '#5ceaff', '#e0fcff'],
} as const
export type Bloom = keyof typeof palette

export function shell(x: number, y: number, at: number, bloom: Bloom, size: number, narrow: boolean) {
  const willow = bloom === 'willow'
  const colors = palette[bloom]
  const count = Math.round((narrow ? 110 : 174) * size)
  const sparks = Array.from({ length: count }, (_, i) => {
    const angle = i * 2.39996 + Math.random() * .06
    const inner = i % 3 === 0
    const speed = inner ? .18 + Math.random() * .5 : .81 + Math.random() * .25
    const phase = Math.random()
    return {
      dx: Math.cos(angle) * speed, dy: Math.sin(angle) * speed,
      hue: colors[inner ? 1 : i % 8 ? 0 : 2],
      drag: 1.65 + Math.random() * 1.1,
      gravity: (willow ? .205 : .13) * (.8 + Math.random() * .45),
      life: (willow ? 1.65 : 1.16) + Math.random() * .93,
      tail: (willow ? .82 : .39) * (.61 + phase * .65),
      phase,
    }
  })
  return { x, y, at, size, colors, sparks, flight: .65 + size * .26, sounded: false }
}

export type Shell = ReturnType<typeof shell>

// 各色光斑只生成一次，复用作烟花光晕和粒子辉光，避免每帧构造数百个渐变。
function halo(color: string) {
  const sprite = document.createElement('canvas')
  sprite.width = sprite.height = 96
  const ctx = sprite.getContext('2d')!
  const glow = ctx.createRadialGradient(48, 48, 0, 48, 48, 48)
  glow.addColorStop(0, color)
  glow.addColorStop(.13, color + '9a')
  glow.addColorStop(.42, color + '36')
  glow.addColorStop(1, color + '00')
  ctx.fillStyle = glow
  ctx.fillRect(0, 0, 96, 96)
  return sprite
}

export class FireworkPainter {
  private lights = new Map(Object.values(palette).flat().map(color => [color, halo(color)]))
  private readonly ctx: CanvasRenderingContext2D
  private width = 0
  private height = 0
  private water = 0
  private radius = 0

  constructor(context: CanvasRenderingContext2D) {
    this.ctx = context
  }

  resize(width: number, height: number) {
    this.width = width
    this.height = height
    this.water = height * (width < height ? .85 : .8)
    this.radius = Math.min(width * (width < height ? .3 : .216), height * .31)
    const scale = Math.min(devicePixelRatio, 2, Math.sqrt(2800000 / (width * height)))
    const { canvas } = this.ctx
    canvas.width = Math.round(width * scale)
    canvas.height = Math.round(height * scale)
    this.ctx.scale(canvas.width / width, canvas.height / height)
    this.ctx.globalCompositeOperation = 'lighter'
    this.ctx.lineCap = 'round'
  }

  clear() { this.ctx.clearRect(0, 0, this.width, this.height) }

  // 零点时金色碎光从湖畔升起，逐渐分散、翻转，随气流落下。
  goldRain(age: number) {
    const ctx = this.ctx
    const sprite = this.lights.get(palette.willow[1])!
    const scale = Math.min(this.width / 750, 1.5)
    ctx.fillStyle = palette.willow[2]
    for (let i = 0; i < 180; i++) {
      const t = age - (i % 13) * .05
      if (t <= 0) continue
      const spread = 1 - Math.exp(-2 * t)
      const flutter = Math.sin(i + t * (2 + i % 5))
      const x = this.width * (.5 + Math.sin(i * 2.4) * (.22 + .33 * spread)) + 15 * flutter
      const y = this.water * (1 - (.67 + .59 * Math.cos(23 * i)) * spread + .047 * t ** 2)
      if (y < 0 || y > this.water) continue
      const radius = (1.5 + (i % 5) * .7) * scale
      ctx.globalAlpha = Math.min(1, t * 4, (5 - age) * .7) * (.4 + .5 * Math.abs(flutter))
      ctx.drawImage(sprite, x - 3 * radius, y - 3 * radius, radius * 6, radius * 6)
      ctx.fillRect(x - radius / 2, y - radius, radius * flutter, radius * 1.6)
    }
  }

  // 从湖岸向外倾斜升空，亮点随接近顶点减速，细屑在主焰后逐渐消散。
  private rocket(burst: Shell, x: number, y: number, age: number) {
    const t = 1 + age / burst.flight
    if (t < 0 || age > .3) return
    const ctx = this.ctx
    const hue = burst.colors[1]
    const sx = this.width * .5 + (x - this.width * .5) * .69
    const distance = this.water - y
    ctx.fillStyle = hue
    for (let i = 0; i < 70; i++) {
      const u = t - i * .006
      if (u < 0) break
      if (u > 1) continue
      const px = sx + (x - sx) * u
      const py = y + distance * (1 - u) ** 1.65
      const fade = 1 - i / 70
      ctx.globalAlpha = fade * fade * .97
      if (!i) {
        ctx.drawImage(this.lights.get(hue)!, px - 15, py - 15, 30, 30)
        ctx.fillRect(px - 1.5, py - 3, 3, 6)
      }
      ctx.fillRect(px + Math.sin(i * 137) * (1 - fade) * 6, py, 1.35, 2.2)
    }
  }

  private reflection(burst: Shell, x: number, age: number, radius: number) {
    const ctx = this.ctx
    const intensity = Math.min(1, age * 6) * Math.max(0, 1 - age / 2.42)
    const center = this.width * .5 + (x - this.width * .5) * .73
    const depth = (this.height - this.water) * .9
    const color = burst.colors[0]
    ctx.globalAlpha = intensity * .56
    ctx.drawImage(this.lights.get(color)!, center - radius * .55, this.water - depth, radius * 1.1, depth * 2)
    for (let i = 0; i < 90; i++) {
      const d = (i / 90) ** 1.65
      const ripple = Math.sin(age * 6 + i * 11)
      const px = center + (Math.sin(i * 91) * (.08 + d * .23) + ripple * .018) * radius
      ctx.globalAlpha = intensity * (.60 + ripple * .35) * (1 - d)
      ctx.fillStyle = burst.colors[i % 3]
      ctx.fillRect(px, this.water + depth * d, radius * (.014 + d * .085), .7 + d)
    }
  }

  paint(burst: Shell, age: number) {
    const ctx = this.ctx
    const x = this.width * burst.x
    const y = this.height * burst.y
    const r = this.radius * burst.size
    this.rocket(burst, x, y, age)
    if (age <= 0) return
    this.reflection(burst, x, age, r)
    const haze = this.lights.get(burst.colors[0])!
    const core = this.lights.get(burst.colors[1])!
    ctx.globalAlpha = .42 * Math.max(0, 1 - age / 2)
    ctx.drawImage(haze, x - r, y - r, 2 * r, 2 * r)
    if (age < .45) {
      ctx.globalAlpha = (1 - age / .45) ** 2
      ctx.drawImage(core, x - r * .45, y - r * .45, .9 * r, .9 * r)
    }

    // 用爆开后的绝对时间求位置。空气阻力使径向速度指数衰减，重力使尾迹下垂。
    const stroke = Math.max(.75, Math.min(1.35, r / 200))
    for (const p of burst.sparks) {
      if (age > p.life) continue
      const distance = r * (1 - Math.exp(-age * p.drag))
      const gx = p.dx * distance + x
      const gy = p.dy * distance + y + r * p.gravity * age ** 2
      if (gy >= this.water) continue
      const fade = 1 - (age / p.life) ** 2
      const twinkle = .73 + .27 * Math.sin(p.phase * 200 + age * 14)
      const light = fade * twinkle
      const from = Math.max(.018, age - p.tail)
      ctx.strokeStyle = ctx.fillStyle = p.hue
      ctx.lineWidth = stroke * (.56 + p.phase * .45)
      // 沿同一条轨迹回溯，后半程由连续亮丝分解成闪烁的余烬。
      if (age > from) {
        const steps = 7
        ctx.beginPath()
        for (let i = 0; i <= steps; i++) {
          const t = from + (age - from) * i / steps
          const travel = r * (1 - Math.exp(-t * p.drag))
          const tx = x + p.dx * travel
          const ty = y + p.dy * travel + r * p.gravity * t ** 2
          ctx.lineTo(tx, ty)
          if (p.phase > .4 && i < steps) {
            ctx.globalAlpha = fade * (.45 + .38 * Math.sin(i * 47 + age * 17 + p.phase * 60))
            ctx.fillRect(tx + Math.cos(i + p.phase) * 1.5, ty + 2 * Math.sin(i * 9), stroke, stroke)
          }
        }
        ctx.globalAlpha = light * (.26 + p.phase * .5) * Math.min(1, .88 / age)
        ctx.stroke()
      }
      if (p.phase > .33) {
        const s = (10 + p.phase * 9) * stroke
        ctx.globalAlpha = light * .85
        ctx.drawImage(this.lights.get(p.hue)!, gx - s / 2, gy - s / 2, s, s)
      }
      ctx.globalAlpha = light
      ctx.fillStyle = burst.colors[2]
      const pixel = stroke * (1.4 + p.phase)
      ctx.fillRect(gx - pixel / 2, gy - pixel / 2, pixel, pixel)
    }
  }
}
