<script setup lang="ts">
import { onMounted, onUnmounted, ref, watch } from 'vue'

import { FireworkPainter, shell, type Bloom, type Shell } from './fireworkPainter'

const props = defineProps<{ motion: boolean; seconds?: number }>()
const emit = defineEmits<{ burst: [strength: number] }>()
const canvas = ref<HTMLCanvasElement>()
let sky: FireworkPainter | undefined
let observer: ResizeObserver | undefined
let frame = 0
let lastPaint = 0
let nextLaunch = 0
let midnight = -Infinity
let narrow = false
let turn = 0
const colors: Bloom[] = ['willow', 'rose', 'ice', 'willow', 'ice', 'rose']
const shells: Shell[] = []

// 坐标按天空比例记录，delay 是从现在到爆开的毫秒数。限制连点时的粒子数。
function add(x: number, y: number, delay: number, bloom: Bloom, size = 1) {
  if (shells.length >= 9) shells.shift()
  shells.push(shell(x, y, performance.now() + delay, bloom, size, narrow))
}

function render(now: number, sound = false) {
  if (!sky) return
  sky.clear()
  for (let i = shells.length - 1; i >= 0; i--) {
    const burst = shells[i]
    const age = (now - burst.at) / 1000
    if (age > 2.6) { shells.splice(i, 1); continue }
    if (age < -burst.flight) continue
    if (age >= 0 && !burst.sounded) {
      burst.sounded = true
      if (sound && age < .2) emit('burst', burst.size)
    }
    sky.paint(burst, age)
  }
  const elapsed = (now - midnight) / 1000
  if (props.motion && elapsed >= 0 && elapsed < 5) sky.goldRain(elapsed)
}

function animate(now: number) {
  frame = requestAnimationFrame(animate)
  if (now - lastPaint < 30) return
  lastPaint = now
  const seconds = props.seconds ?? Infinity
  if (now >= nextLaunch && (seconds > 10 || seconds === 0)) {
    const side = .1 + Math.random() * .10
    const x = turn % 2 ? 1 - side : side
    const y = (narrow ? .15 : .21) + Math.random() * .21
    const delay = turn === 0 ? 610 : 900
    add(x, y, delay, colors[turn % colors.length], .79 + Math.random() * .21)
    if (turn % 3 === 0) add(x < .5 ? .24 : .76, y + .13, delay + 290, 'willow', .46)
    turn++
    nextLaunch = now + 980 + Math.random() * 420
  }
  render(now, true)
}

function restart() {
  cancelAnimationFrame(frame)
  if (!sky || !canvas.value || document.hidden) return
  const { clientWidth: w, clientHeight: h } = canvas.value
  if (!w || !h) return
  narrow = w < h
  sky.resize(w, h)
  shells.length = 0
  turn = 0
  add(narrow ? .11 : .154, narrow ? .21 : .29, -735, 'willow')
  add(narrow ? .92 : .85, narrow ? .29 : .34, -535, 'ice')
  add(narrow ? .19 : .24, narrow ? .31 : .46, -405, 'rose', .46)
  add(.73, .18, -825, 'willow', .45)
  render(performance.now())
  if (props.motion) {
    nextLaunch = performance.now()
    frame = requestAnimationFrame(animate)
  }
}

// 最后十秒两岸接力。最后一对焰火落在零点，紧接页面触发的庆祝序列。
watch(() => props.seconds, seconds => {
  if (!sky || document.hidden || !props.motion || !seconds || seconds > 10) return
  const x = seconds % 2 ? .14 : .86
  const y = .19 + (seconds % 3) * .089
  add(x, y, 900, colors[seconds % colors.length])
  if (seconds <= 5) add(1 - x, .52 - y, 990, 'willow', .78)
})

function celebrate(finale = false) {
  if (!sky || document.hidden) return
  if (!props.motion) {
    restart()
    add(.5, .13, -610, 'rose', .7)
    render(performance.now())
    return
  }
  if (finale) midnight = performance.now()
  add(.14, .36, 470, 'willow')
  add(.86, .36, 580, 'rose')
  add(.28, .18, 1130, 'ice', .78)
  add(.72, .18, 1270, 'willow', .78)
  add(.5, .105, 1740, 'willow', .7)
  add(.1, .26, 2150, 'rose')
  add(.9, .26, 2260, 'ice')
  nextLaunch = performance.now() + 2900
}

function launch(event: MouseEvent) {
  if (!sky || !canvas.value) return
  const x = event.offsetX / canvas.value.clientWidth
  const y = Math.min(.65, event.offsetY / canvas.value.clientHeight)
  const bloom = colors[Math.floor(Math.random() * colors.length)]
  if (!props.motion) restart()
  add(x, y, props.motion ? 515 : -620, bloom)
  if (!props.motion) render(performance.now())
}

defineExpose({ celebrate })
watch(() => props.motion, restart)
onMounted(() => {
  const context = canvas.value?.getContext('2d')
  if (!context || !canvas.value) return
  sky = new FireworkPainter(context)
  restart()
  observer = new ResizeObserver(restart)
  observer.observe(canvas.value)
  document.addEventListener('visibilitychange', restart)
})
onUnmounted(() => {
  cancelAnimationFrame(frame)
  observer?.disconnect()
  document.removeEventListener('visibilitychange', restart)
})
</script>

<template>
  <canvas ref="canvas" aria-hidden="true" @click="launch" />
</template>

<style scoped>
canvas {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  cursor: crosshair;
  mix-blend-mode: screen;
  mask-image: radial-gradient(ellipse 35% 36% at 50% 43%, #0002 33%, #000 100%);
}
@media (orientation: portrait) {
  canvas { mask-image: radial-gradient(ellipse 58% 33% at 50% 45%, #0002 42%, #000); }
}
</style>
