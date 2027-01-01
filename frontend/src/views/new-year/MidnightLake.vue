<script setup lang="ts">
import { onMounted, onUnmounted, ref, useId } from 'vue'

defineProps<{ motion: boolean, arrived: boolean }>()
const canvas = ref<HTMLCanvasElement>()
const id = useId()
let observer: ResizeObserver | undefined
let frame = 0

// 只在画布大小变化时绘制风景。固定种子，倒计时、烟花和暂停均不会重新生成山脊。
function paint() {
  const el = canvas.value
  if (!el) return
  const w = el.clientWidth
  const h = el.clientHeight
  if (!w || !h) return
  const ratio = Math.min(window.devicePixelRatio, 2, Math.sqrt(3_500_000 / (w * h)))
  const width = Math.round(w * ratio)
  const height = Math.round(h * ratio)
  if (el.hasAttribute('width') && el.width === width && el.height === height) return
  const ctx = el.getContext('2d', { alpha: false })
  if (!ctx) return
  el.width = width
  el.height = height
  ctx.scale(el.width / w, el.height / h)
  const shore = h * (w < h ? .85 : .8)
  const unit = Math.max(.72, Math.min(w / 1130, h / 760, 1.5))
  let seed = 2027
  function random() {
    seed = seed * 16807 % 2147483647
    return seed / 2147483647
  }
  function scatter() { return random() + random() + random() - 1.5 }

  const light = (x: number, y: number, rx: number, ry: number, color: string) => {
    ctx.save()
    ctx.translate(x, y)
    ctx.scale(rx, ry)
    const glow = ctx.createRadialGradient(0, 0, 0, 0, 0, 1)
    glow.addColorStop(0, color)
    glow.addColorStop(1, color.slice(0, 7) + '00')
    ctx.fillStyle = glow
    ctx.fillRect(-1, -1, 2, 2)
    ctx.restore()
  }

  const sky = ctx.createLinearGradient(0, 0, 0, shore)
  sky.addColorStop(0, '#100a20')
  sky.addColorStop(.48, '#221437')
  sky.addColorStop(.75, '#5e2448')
  sky.addColorStop(.9, '#be4340')
  sky.addColorStop(1, '#ffba6f')
  ctx.fillStyle = sky
  ctx.fillRect(0, 0, w, h)
  light(w * .08, h * .24, w * .36, h * .45, '#c1222259')
  light(w * .92, h * .24, w * .36, h * .45, '#c1222259')
  light(w * .54, shore, w * .28, h * .11, '#ffe19dd1')

  // 银河从左侧滑向右上角。星尘和大气晕分开采样，保留正中的暗部。
  for (let i = 0; i < 1800; i++) {
    const t = random()
    const x = t * w
    const y = (.32 - .41 * t + .036 * Math.cos(t * 11) + scatter() * .115) * h
    if (i < 170) {
      const r = (.015 + random() * .1) * h
      light(x, y, r * 1.6, r, ['#ff966512', '#fdb49012', '#ef5c671b', '#19062135'][i % 4])
    } else {
      ctx.fillStyle = i % 5 ? '#a8bfff63' : '#ffebbc9e'
      const r = (.28 + random() * .85) * unit
      ctx.fillRect(x, y, r, r)
    }
  }
  const count = Math.min(1900, Math.max(580, w * h / 840))
  for (let i = 0; i < count; i++) {
    const x = random() * w
    const y = random() * shore
    const size = (.38 + random() ** 3 * 1.5) * unit
    const color = ['#ffdda8', '#ccdcff', '#eef7ff'][i % 3]
    ctx.globalAlpha = .35 + random() * .65
    if (i % 18 === 0) light(x, y, size * 5, size * 5, color + '66')
    ctx.fillStyle = color
    if (i % 64 === 0) {
      const arm = Math.max(2.5, size * 3)
      ctx.fillRect(x - arm, y - .4, arm * 2, .8)
      ctx.fillRect(x - .4, y - arm * 1.5, .8, arm * 3)
    }
    ctx.fillRect(x - size / 2, y - size / 2, size, size)
  }
  ctx.globalAlpha = 1
  light(w * .5, h * .42, w * .38, h * .4, '#02051bac')

  // 逐层细分山脊。逆光山坡只在朝向天际线的那一侧露出金边。
  const layers = [
    ['#873447', '#df785a', [18, 22, 14, 19, 11, 13, 8, 5, 7, 5, 9, 15, 13, 19, 16, 23, 18]],
    ['#552140', '#aa5168', [16, 13, 17, 11, 14, 9, 5, 7, 3, 6, 4, 10, 14, 12, 18, 14, 16]],
    ['#212b59', '#5a5380', [10, 15, 10, 12, 8, 6, 4, 2, 4, 2, 3, 7, 9, 7, 13, 10, 14]],
    ['#152044', '#273864', [13, 8, 9, 5, 6, 3, 1, 2, 0, 1, 2, 4, 5, 8, 7, 10, 9]],
    ['#080f2a', '#101933', [7, 6, 4, 3, 2, 1, 0, 0, 0, 0, 0, 1, 2, 4, 4, 6, 8]],
  ] as const
  const slope = Math.min(h * .01, w * .012)
  layers.forEach(([top, base, profile], layer) => {
    let ridge = profile.map(v => v * slope)
    let roughness = slope * (4 - layer * .58)
    while (ridge.length < w * .7) {
      ridge = ridge.flatMap((height, i) => !i ? [height] : [
        Math.max(0, (height + ridge[i - 1]) / 2 + (random() - .5) * roughness), height,
      ])
      roughness *= .56
    }
    const step = w / (ridge.length - 1)
    const shade = ctx.createLinearGradient(0, shore - Math.max(...ridge), 0, shore)
    shade.addColorStop(0, top)
    shade.addColorStop(1, base)
    ctx.fillStyle = shade
    ctx.beginPath()
    ctx.moveTo(0, shore)
    ridge.forEach((y, i) => ctx.lineTo(i * step, shore - y))
    ctx.lineTo(w, shore)
    ctx.fill()
    ctx.strokeStyle = layer < 2 ? '#ffceafad' : '#b4aaff45'
    ctx.lineWidth = .65
    ctx.beginPath()
    for (let i = 1; i < ridge.length; i++) {
      if ((ridge[i] - ridge[i - 1]) * (i * step - w * .5) <= 0) continue
      ctx.moveTo((i - 1) * step, shore - ridge[i - 1])
      ctx.lineTo(i * step, shore - ridge[i])
    }
    ctx.stroke()
    if (layer < 4) {
      light(w * (.26 + .13 * layer), shore - slope * (5 - layer), w * .36, slope * 3.5, '#f9cce33c')
    }
  })

  // 近岸的涟漪宽而稀疏，远处的灯光在水面拉出细碎的金色倒影。
  const depth = h - shore
  const water = ctx.createLinearGradient(0, shore, 0, h)
  water.addColorStop(0, '#564977')
  water.addColorStop(.3, '#202f58')
  water.addColorStop(1, '#040817')
  ctx.fillStyle = water
  ctx.fillRect(0, shore, w, depth)
  // 只取临水一段山景。按像素行扰动倒影，避免循环读取整块画布。
  const mirror = document.createElement('canvas')
  mirror.width = width
  mirror.height = Math.round(depth * ratio)
  const band = mirror.height / .68
  mirror.getContext('2d')?.drawImage(el, 0, Math.floor(height * shore / h - band), width, band, 0, 0, width, mirror.height)
  ctx.globalAlpha = .66
  for (let i = 0; i < mirror.height; i++) {
    const t = i / mirror.height
    const dx = scatter() * (1 + t * 14)
    const jitter = Math.round(scatter() * t * 8)
    ctx.drawImage(mirror, 0, mirror.height - i - 1 + jitter, width, 1, dx, shore + t * depth, w, depth / mirror.height + .5)
  }
  ctx.globalAlpha = 1
  light(w * .52, shore, w * .22, depth * .85, '#ffaa8b89')
  light(w * .52, shore, w * .44, depth * .15, '#ffb19083')
  for (let i = 0; i < 1100; i++) {
    const t = random() ** 1.7
    const size = (2 + random() * (12 + 64 * t)) * unit
    ctx.fillStyle = i % 3 ? '#03081942' : '#b9bfff33'
    ctx.fillRect(random() * w, shore + t * depth, size, .45 + t * 1.4)
  }
  for (const [center, spread, intensity] of [[.24, .28, 1], [.75, .3, 1], [.52, .18, .52]]) {
    light(center * w, shore, spread * w * .66, 14 * unit, '#ff993d43')
    for (let i = 0; i < spread * w * .62; i++) {
      const x = (center + scatter() * spread * .48) * w
      const size = (.3 + random() ** 2 * 1.65) * unit * intensity
      const y = shore - (2 + random() ** 3 * 8) * unit
      const color = i % 3 ? '#ffba62' : '#fff4b8'
      if (size > .94) light(x, y, size * 4.5, size * 3.7, '#ff99278a')
      ctx.fillStyle = color
      ctx.fillRect(x, y, size, size)
      for (let j = 0; j < 5; j++) {
        const t = random() ** 2
        ctx.globalAlpha = (1 - t) * .74
        ctx.fillRect(x + scatter() * (3 + 14 * t), shore + (2 + t * size * 24), size * (1 + 6 * t), unit)
      }
      ctx.globalAlpha = 1
    }
  }
  for (let i = 0; i < 125; i++) {
    const t = random() ** 1.5
    ctx.fillStyle = i % 3 ? '#ffe2a987' : '#ffb06b6b'
    ctx.fillRect(w * (.52 + scatter() * (.07 + t * .07)), shore + t * depth * .81, unit * (3 + random() * (9 + t * 27)), .86 * unit)
  }
  const fade = ctx.createLinearGradient(0, shore, 0, h)
  fade.addColorStop(0, '#03071a00')
  fade.addColorStop(1, '#020513ed')
  ctx.fillStyle = fade
  ctx.fillRect(0, shore, w, depth)

  // 两侧近岸随透视向中心渐退。
  ctx.fillStyle = '#030718'
  for (const side of [-1, 1]) {
    const bankWidth = Math.min(w * .24, depth * 2)
    ctx.beginPath()
    for (let i = 0; i < bankWidth; i += 3) {
      const t = 1 - i / bankWidth
      const x = (side < 0 ? w : 0) + i * side
      const base = h - depth * .45 * t ** 1.5
      const pine = random() ** 2 * Math.min(depth * .76, bankWidth * .66) * t
      ctx.moveTo(x - 3, base)
      ctx.lineTo(x + 3, base)
      ctx.lineTo(x + 3, h)
      ctx.lineTo(x - 3, h)
      ctx.closePath()
      if (pine < 3) continue
      for (let b = 0; b < 9; b++) {
        const tip = base - pine * (1 - b / 10)
        const arm = pine * (.04 + b * .017)
        ctx.moveTo(x, tip)
        ctx.lineTo(x + arm * (.65 + random() * .65), tip + pine * .22)
        ctx.lineTo(x, tip + pine * .18)
        ctx.lineTo(x - arm * (.65 + random() * .65), tip + pine * .21)
        ctx.closePath()
      }
    }
    ctx.fill()
  }
}

onMounted(() => {
  paint()
  observer = new ResizeObserver(() => {
    cancelAnimationFrame(frame)
    frame = requestAnimationFrame(paint)
  })
  if (canvas.value) observer.observe(canvas.value)
})
onUnmounted(() => {
  observer?.disconnect()
  cancelAnimationFrame(frame)
})
</script>

<template>
  <div class="midnight-lake" :class="{ motion, arrived }" aria-hidden="true">
    <canvas ref="canvas" />
    <div class="dawn" />
    <i v-for="i in 3" :key="i" class="comet" />
    <svg class="skiff" viewBox="0 0 160 106" fill="none">
      <defs>
        <radialGradient :id="id + 'lamp'">
          <stop stop-color="#fff7dc" />
          <stop offset=".26" stop-color="#ffb44a" stop-opacity=".89"/>
          <stop offset="1" stop-color="#ff6821" stop-opacity="0"/>
        </radialGradient>
      </defs>
      <path fill="#060a1a" d="M13 51Q75 61 148 48L130 63H32ZM34 55L51 41H111L122 54Z" />
      <path d="M20 52Q87 61 140 50M30 65H132M45 70H105" stroke="#ffe4a9" stroke-opacity=".42" />
      <path fill="#ffc36f" d="M50 39H108V53H50Z" />
      <path d="M41 37Q63 39 78 24Q92 39 119 37L108 43H48Z" fill="#070b17" stroke="#e7a151" stroke-width="1.2" />
      <path d="M62 39V56M79 38V56M96 39V56" stroke="#33191c" stroke-width="3" />
      <path d="M122 54V29H132V37" stroke="#0a0c20" stroke-width="2" />
      <circle cx="132" cy="39" r="5" fill="#ff9445" />
      <ellipse cx="79" cy="49" rx="54" ry="40" :fill="'url(#' + id + 'lamp)'" opacity=".75" />
      <circle cx="132" cy="40" r="19" :fill="'url(#' + id + 'lamp)'" />
      <path class="glint" stroke="#ffcf75" stroke-width="2" d="M56 67H109M70 71H87M47 75H83M90 75H100M66 80H101M84 86H97M62 92H75M110 69H128M127 74H138M122 78H129" />
    </svg>
  </div>
</template>

<style scoped>
.midnight-lake, canvas, .dawn { position: absolute; inset: 0; width: 100%; height: 100%; pointer-events: none; }
.midnight-lake { overflow: hidden; background: #071024; }
.dawn {
  background: radial-gradient(ellipse 48% 32% at 50% 80%, #ff943f5c, transparent);
  opacity: 0;
}
.arrived .dawn { opacity: 1; }
.skiff { position: absolute; left: 68%; top: 87%; width: clamp(4rem, 8vw, 9rem); translate: -50% -58%; }
.comet {
  position: absolute;
  height: 1px;
  width: min(19vw, 14rem);
  background: linear-gradient(90deg, #fff1c3, #a8ceff60 23%, transparent);
  rotate: -26deg;
  opacity: 0;
}
.comet::after {
  content: '';
  position: absolute;
  inset: -1px auto auto 0;
  width: 3px;
  height: 3px;
  border-radius: 50%;
  background: #fff6e8;
  box-shadow: 0 0 9px 2px #ffa952b3;
}
.comet:nth-of-type(1) { left: 16%; top: 15%; }
.comet:nth-of-type(2) { left: 61%; top: 18%; animation-delay: 4s; }
.comet:nth-of-type(3) { left: 76%; top: 41%; animation-delay: 9s; }
@media (orientation: portrait) {
  .skiff { left: 81%; top: 90%; width: clamp(3.7rem, 13vw, 6rem); }
}
@media (prefers-reduced-motion: no-preference) {
  .motion .dawn { transition: opacity 1.5s ease-out; }
  .motion .skiff { animation: sail 14s ease-in-out infinite alternate; }
  .motion .glint { animation: shimmer 1.7s ease-in-out infinite alternate; }
  .motion .comet { animation-name: streak; animation-duration: 15s; animation-iteration-count: infinite; }
}
@keyframes sail { to { transform: translate(14%, 3px); } }
@keyframes shimmer { to { opacity: .36; } }
@keyframes streak {
  0% { opacity: 0; transform: translateX(130%); }
  2% { opacity: 1; }
  9%, 100% { opacity: 0; transform: translateX(-136%); }
}
</style>
