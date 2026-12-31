<script setup lang="ts">
import { onMounted, onUnmounted, ref, watch } from 'vue'

const props = defineProps<{ motion: boolean }>()
const canvas = ref<HTMLCanvasElement>()
let ctx: CanvasRenderingContext2D
let width = 0
let height = 0
let frame = 0
let lastPaint = 0
let nextLaunch = 0
let left = true
const colors = ['#ffc16b', '#ff9b84', '#a8cdff', '#ffe4a6']
const shells: ReturnType<typeof shell>[] = []

// 烟花用相对位置，旋转屏幕后仍与湖岸对齐。一次只保留少量焰火。
function shell(x: number, y: number, start: number, color: string) {
  const sparks = Array.from({ length: 174 }, (_, i) => {
    const angle = i * 2.4 + Math.random() * .07
    const speed = i % 2 ? .78 + Math.random() * .26 : .12 + Math.random() * .68
    return {
      x: Math.cos(angle) * speed, y: Math.sin(angle) * speed,
      life: 1.4 + Math.random() * 1.05, bright: Math.random(),
    }
  })
  return { x, y, start, color, sparks }
}

function add(x: number, y: number, delay: number, color: string) {
  if (shells.length >= 7) shells.shift()
  shells.push(shell(x, y, performance.now() + delay, color))
}

function glow(x: number, y: number, radius: number, color: string) {
  const gradient = ctx.createRadialGradient(x, y, 0, x, y, radius)
  gradient.addColorStop(0, color)
  gradient.addColorStop(1, color + '00')
  ctx.fillStyle = gradient
  ctx.fillRect(x - radius, y - radius, 2 * radius, 2 * radius)
}

function draw(burst: ReturnType<typeof shell>, t: number) {
  const x = width * burst.x
  const y = height * burst.y
  const size = Math.min(width * .21, height * .224)
  const shore = height * .8
  if (t < 0) {
    if (t < -.65) return
    const top = y + (shore - y) * (t / .65) ** 2
    ctx.globalAlpha = .9
    glow(x, top, 5, '#fff4cf')
    const tail = ctx.createLinearGradient(x, top, x, top + size * .36)
    tail.addColorStop(0, burst.color)
    tail.addColorStop(1, burst.color + '00')
    ctx.fillStyle = tail
    ctx.fillRect(x - .7, top, 1.4, size * .36)
    return
  }
  ctx.globalAlpha = Math.max(0, .26 - t * .18)
  glow(x, y, size * .88, burst.color)
  // 指数衰减模拟空气阻力，沿上一小段轨迹绘制尾迹，重力使外圈逐渐下垂。
  const radius = size * (1 - Math.exp(-2.7 * t))
  const fall = size * .16 * t ** 2
  ctx.lineWidth = Math.max(.8, size / 170)
  for (const p of burst.sparks) {
    if (t >= p.life) continue
    const px = x + p.x * radius
    const py = y + p.y * radius + fall
    const before = Math.max(0, t - .15 - p.bright * .32)
    const tail = size * (1 - Math.exp(-2.7 * before))
    const light = (1 - t / p.life) * (.6 + .4 * p.bright)
    ctx.globalAlpha = light * .68
    ctx.strokeStyle = burst.color
    ctx.beginPath()
    ctx.moveTo(x + p.x * tail, y + p.y * tail + size * .16 * before ** 2)
    ctx.quadraticCurveTo(px, py - (t - before) * size * .16 * t, px, py)
    ctx.stroke()
    ctx.globalAlpha = light
    ctx.fillStyle = p.bright > .48 ? '#fff3cc' : burst.color
    ctx.fillRect(px - 1, py - 1, 1 + p.bright * 1.6, 1 + p.bright * 1.6)
    if (p.bright > .65) {
      ctx.globalAlpha = light * .66
      glow(px, py, 5 + p.bright * 3, burst.color)
    }
  }
}

function render(now: number) {
  ctx.clearRect(0, 0, width, height)
  for (let i = shells.length - 1; i >= 0; i--) {
    const age = (now - shells[i].start) / 1000
    if (age > 2.5) shells.splice(i, 1)
    else draw(shells[i], age)
  }
}

function animate(now: number) {
  frame = requestAnimationFrame(animate)
  if (now - lastPaint < 30 || (!shells.length && now < nextLaunch)) return
  lastPaint = now
  if (now >= nextLaunch) {
    const side = .08 + Math.random() * .14
    add(left ? side : 1 - side, .16 + Math.random() * .35, 650, colors[Math.floor(Math.random() * colors.length)])
    left = !left
    nextLaunch = now + 1900 + Math.random() * 1700
  }
  render(now)
}

function resize() {
  if (!canvas.value) return
  width = canvas.value.clientWidth
  height = canvas.value.clientHeight
  const scale = Math.min(window.devicePixelRatio, 2, 2400 / width)
  canvas.value.width = Math.round(width * scale)
  canvas.value.height = Math.round(height * scale)
  ctx.scale(scale, scale)
  ctx.globalCompositeOperation = 'lighter'
  restart()
}

function restart() {
  cancelAnimationFrame(frame)
  if (document.hidden || !ctx) return
  shells.length = 0
  const narrow = width < height
  add(narrow ? .12 : .15, narrow ? .21 : .26, -550, colors[0])
  add(narrow ? .94 : .86, narrow ? .32 : .36, -410, colors[1])
  render(performance.now())
  if (props.motion) {
    nextLaunch = performance.now() + 800
    frame = requestAnimationFrame(animate)
  }
}

function celebrate() {
  if (!ctx) return
  if (!props.motion) {
    restart()
    add(.45 + Math.random() * .1, .15, -470, colors[2])
    render(performance.now())
    return
  }
  for (const [i, x] of [.24, .8, .52, .1, .92].entries()) {
    add(x, i === 2 ? .13 : .26 + Math.random() * .23, 420 + i * 380, colors[i % colors.length])
  }
  nextLaunch = performance.now() + 3200
}

function launch(event: MouseEvent) {
  if (!ctx || !canvas.value) return
  const x = event.offsetX / width
  const y = Math.min(.68, event.offsetY / height)
  const color = colors[Math.floor(Math.random() * colors.length)]
  if (props.motion) add(x, y, 470, color)
  else {
    restart()
    add(x, y, -470, color)
    render(performance.now())
  }
}

defineExpose({ celebrate })
watch(() => props.motion, restart)
onMounted(() => {
  const context = canvas.value?.getContext('2d')
  if (!context) return
  ctx = context
  resize()
  window.addEventListener('resize', resize)
  document.addEventListener('visibilitychange', restart)
})
onUnmounted(() => {
  cancelAnimationFrame(frame)
  window.removeEventListener('resize', resize)
  document.removeEventListener('visibilitychange', restart)
})
</script>

<template>
  <canvas ref="canvas" aria-hidden="true" @click="launch" />
</template>

<style scoped>
canvas { position: absolute; inset: 0; width: 100%; height: 100%; cursor: crosshair; }
@media (orientation: portrait) {
  canvas { mask-image: radial-gradient(ellipse 52% 33% at center, #0004 38%, #000); }
}
</style>
