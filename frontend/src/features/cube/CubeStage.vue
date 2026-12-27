<script setup lang="ts">
import { computed, onBeforeUnmount, ref, useId, watch } from 'vue'
import { projectCube } from './stage'

const props = withDefaults(defineProps<{
  state: string
  colors: Record<string, string>
  move?: string
  highlight?: string
  duration?: number
  painting?: boolean
}>(), { move: '', duration: 520 })
const emit = defineEmits<{ pick: [index: number]; turned: [] }>()
const uid = useId()
const initialYaw = -Math.PI * 0.21
const initialPitch = -Math.PI * 0.155
const yaw = ref(initialYaw)
const pitch = ref(initialPitch)
const progress = ref(0)
const panels = computed(() => projectCube(yaw.value, pitch.value, props.move, progress.value, props.highlight))

let rotationFrame = 0
let viewFrame = 0
let tap: { timer: number; x: number; y: number; index?: string } | undefined
const reduced = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches
const smooth = (t: number) => t * t * (3 - 2 * t)

watch(() => props.move, (move) => {
  cancelAnimationFrame(rotationFrame)
  progress.value = 0
  if (!move) return
  clearTap()
  const duration = reduced() ? 0 : props.duration
  const start = performance.now()
  function advance(now: number) {
    const t = duration > 0 ? Math.max(0, Math.min(1, (now - start) / duration)) : 1
    progress.value = smooth(t)
    if (t < 1) rotationFrame = requestAnimationFrame(advance)
    else emit('turned')
  }
  rotationFrame = requestAnimationFrame(advance)
}, { immediate: true })

function resetView() {
  clearTap()
  cancelAnimationFrame(viewFrame)
  const start = performance.now()
  const delta = yaw.value - initialYaw
  const nearest = Math.atan2(Math.sin(delta), Math.cos(delta))
  const tilt = pitch.value - initialPitch
  function align(now: number) {
    const t = reduced() ? 1 : Math.min(1, Math.max(0, (now - start) / 320))
    yaw.value = initialYaw + nearest * (1 - smooth(t))
    pitch.value = initialPitch + tilt * (1 - smooth(t))
    if (t < 1) viewFrame = requestAnimationFrame(align)
  }
  viewFrame = requestAnimationFrame(align)
}
defineExpose({ resetView })

let drag: {
  id: number; x: number; y: number; yaw: number; pitch: number
  index?: string; moved: boolean; scale: number
} | null = null

// 等待同一位置的第二次点按，避免双击回正时误填色。点其他格或换色前先提交上次输入。
function clearTap() {
  if (!tap) return
  clearTimeout(tap.timer)
  tap = undefined
  document.removeEventListener('pointerdown', flushOutside, true)
}

function commitTap() {
  const index = tap?.index
  clearTap()
  if (!props.move && index !== undefined) emit('pick', Number(index))
}

function flushOutside(event: PointerEvent) {
  if (!(event.target instanceof Element) || !event.target.closest('.cube-stage')) commitTap()
}

function startDrag(event: PointerEvent) {
  if (!event.isPrimary || event.button !== 0) return
  const svg = event.currentTarget as SVGSVGElement
  const { width, height } = svg.getBoundingClientRect()
  const sticker = (event.target as Element).closest<SVGGElement>('[data-index]')
  const index = props.move ? undefined : sticker?.dataset.index
  if (tap) {
    if (tap.index === index && Math.hypot(tap.x - event.clientX, tap.y - event.clientY) <= 10) {
      clearTimeout(tap.timer)
    } else commitTap()
  }
  cancelAnimationFrame(viewFrame)
  svg.setPointerCapture(event.pointerId)
  drag = {
    id: event.pointerId, x: event.clientX, y: event.clientY, moved: false,
    yaw: yaw.value, pitch: pitch.value, index,
    scale: Math.PI / Math.max(160, Math.min(width, height) * 0.8),
  }
}

function tilt(angle: number) {
  return Math.min(Math.PI / 2, Math.max(-Math.PI / 2, angle))
}

function onDrag(event: PointerEvent) {
  if (!drag || event.pointerId !== drag.id) return
  const dx = event.clientX - drag.x
  const dy = event.clientY - drag.y
  if (!drag.moved && Math.hypot(dx, dy) < 5) return
  drag.moved = true
  yaw.value = drag.yaw + dx * drag.scale
  pitch.value = tilt(drag.pitch - dy * drag.scale)
}

function endDrag(event: PointerEvent) {
  if (!drag || event.pointerId !== drag.id) return
  const { moved, index } = drag
  drag = null
  if (event.type !== 'pointerup' || moved) return commitTap()
  if (tap) return resetView()
  tap = { timer: window.setTimeout(commitTap, 270), x: event.clientX, y: event.clientY, index }
  document.addEventListener('pointerdown', flushOutside, true)
}

function onKey(event: KeyboardEvent) {
  const step = Math.PI / 12
  if (event.key === 'Home') resetView()
  else if (['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'].includes(event.key)) {
    cancelAnimationFrame(viewFrame)
    if (event.key === 'ArrowLeft') yaw.value -= step
    if (event.key === 'ArrowRight') yaw.value += step
    if (event.key === 'ArrowUp') pitch.value = tilt(pitch.value + step)
    if (event.key === 'ArrowDown') pitch.value = tilt(pitch.value - step)
  } else return
  event.stopPropagation()
  event.preventDefault()
}

onBeforeUnmount(() => {
  clearTap()
  cancelAnimationFrame(rotationFrame)
  cancelAnimationFrame(viewFrame)
})
</script>

<template>
  <svg class="cube-stage" viewBox="-2.7 -2.7 5.4 5.4" role="group" tabindex="0"
    :data-paint="painting ? '' : undefined"
    :aria-label="painting ? '拖动贴纸连续填色，拖动空白处或使用方向键旋转视角' : '三阶魔方预览，可拖动或使用方向键旋转，双击或按 Home 键回到初始视角'"
    @pointerdown="startDrag" @pointermove="onDrag" @pointerup="endDrag"
    @lostpointercapture="endDrag" @pointercancel="endDrag" @touchmove.prevent @keydown="onKey">
    <defs>
      <radialGradient :id="uid + '-shadow'">
        <stop stop-color="#040814" stop-opacity=".44" />
        <stop offset="1" stop-color="#040814" stop-opacity="0" />
      </radialGradient>
      <linearGradient :id="uid + '-plastic'" x2=".45" y2="1">
        <stop stop-color="#343b49" />
        <stop offset=".42" stop-color="#222734" />
        <stop offset="1" stop-color="#121722" />
      </linearGradient>
      <linearGradient :id="uid + '-sheen'" x2=".24" y2="1">
        <stop stop-color="#fff" stop-opacity=".2" />
        <stop offset=".48" stop-color="#fff" stop-opacity=".02" />
        <stop offset="1" stop-color="#030720" stop-opacity=".07" />
      </linearGradient>
    </defs>
    <ellipse cx="0" cy="2.18" rx="1.88" ry=".35" :fill="`url(#${uid}-shadow)`" />
    <g v-for="panel in panels" :key="panel.key" :transform="panel.transform">
      <rect :x="panel.x" :y="panel.y" :width="panel.width" :height="panel.height"
        rx=".09" fill="#0d111a" stroke="#0d111a" stroke-width=".015" />
      <g v-for="tile in panel.tiles" :key="tile.id" :transform="`translate(${tile.x} ${tile.y})`"
        :data-index="panel.inside ? undefined : panel.face * 9 + tile.id">
        <rect x="-.49" y="-.49" width=".98" height=".98" rx=".109"
          :fill="`url(#${uid}-plastic)`" stroke="#0004" stroke-width=".012" />
        <template v-if="!panel.inside">
          <rect x="-.44" y="-.44" width=".88" height=".88" rx=".092"
            :fill="colors[state[panel.face * 9 + tile.id]]" stroke="#101421" stroke-width=".024" />
          <rect class="sheen" x="-.425" y="-.425" width=".85" height=".85" rx=".085"
            :fill="`url(#${uid}-sheen)`" stroke="#ffffff47" stroke-width=".019" />
        </template>
      </g>
      <rect :x="panel.x" :y="panel.y" :width="panel.width" :height="panel.height"
        rx=".09" fill="#020616" :opacity="panel.shade" pointer-events="none" />
      <rect v-if="panel.highlighted" :x="panel.x + .025" :y="panel.y + .025"
        :width="panel.width - .05" :height="panel.height - .05" rx=".086"
        fill="none" stroke="#ffe5ad" stroke-width=".035" pointer-events="none" />
    </g>
  </svg>
</template>

<style scoped>
.cube-stage {
  display: block;
  width: 100%;
  height: 100%;
  cursor: grab;
  touch-action: none;
  user-select: none;
  -webkit-tap-highlight-color: transparent;
}
.cube-stage:active { cursor: grabbing; }
.cube-stage[data-paint] [data-index] { cursor:crosshair; }
.cube-stage:focus:not(:focus-visible) { outline:none; }
.cube-stage:focus-visible { outline: 2px solid var(--color-accent); outline-offset: -3px; }
@media (hover: hover) {
  .cube-stage:not(:active) [data-index]:hover .sheen { stroke: #ffffffe0; stroke-width: .04; }
}
</style>
