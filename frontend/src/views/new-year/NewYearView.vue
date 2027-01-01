<script setup lang="ts">
import {
  ArrowLeft, CirclePlay, Maximize, Minimize, Pause, Play, Sparkles, Square, Volume2, VolumeX,
} from '@lucide/vue'
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'

import { festivalDate, SPRING_FESTIVAL_ISO, useNewYear } from '../../composables/useNewYear'
import { setPageMeta } from '../../composables/usePageMeta'
import FinalSeconds from './FinalSeconds.vue'
import Fireworks from './Fireworks.vue'
import LuminousDigits from './LuminousDigits.vue'
import MidnightLake from './MidnightLake.vue'
import SpringLanterns from './SpringLanterns.vue'
import { useCelebrationSound } from './useCelebrationSound'
import YearMark from './YearMark.vue'

const clock = useNewYear()
const { soundOn, soundAvailable, toggleSound, burst, tick } = useCelebrationSound()
const fireworks = ref<InstanceType<typeof Fireworks>>()
const preference = window.matchMedia('(prefers-reduced-motion: reduce)')
const motion = ref(!preference.matches)
const full = ref(false)
const scene = ref<HTMLElement>()
const canExpand = document.fullscreenEnabled
const fullscreenError = ref(false)
const standalone = location.protocol === 'file:'

// 预演仅影响当前页面。真实零点将近时，把舞台留给真正的倒数。
const finalSeconds = 10
const greetingSeconds = 6
const preview = ref<number | null>(null)
const canPreview = computed(() => {
  const reserve = preview.value === null ? finalSeconds + greetingSeconds : 0
  return !clock.value.seconds || clock.value.seconds > finalSeconds + reserve
})
const seconds = computed(() => preview.value ?? clock.value.seconds)
const counting = computed(() => seconds.value > 0 && seconds.value <= finalSeconds)
const arrived = computed(() => seconds.value === 0)
const greeting = '春节快乐'
const countdownTitle = '春节倒计时'
let previewTimer: number | undefined

function stopPreview() {
  window.clearTimeout(previewTimer)
  preview.value = null
}
function togglePreview() {
  if (preview.value !== null || !canPreview.value) return stopPreview()
  const deadline = performance.now() + finalSeconds * 1000
  function advance() {
    const left = deadline - performance.now()
    if (left <= -greetingSeconds * 1000) return stopPreview()
    preview.value = Math.max(0, Math.ceil(left / 1000))
    const delay = left > 0 ? left - (preview.value - 1) * 1000 : left + greetingSeconds * 1000
    previewTimer = window.setTimeout(advance, Math.ceil(delay))
  }
  advance()
}

watch(canPreview, allowed => { if (!allowed) stopPreview() })
watch(() => clock.value.seconds === 0, value => {
  setPageMeta({ title: '2027 ' + (value ? greeting : countdownTitle) })
}, { immediate: true })
watch([seconds, preview], ([value, simulated], [, previousPreview]) => {
  if (value > finalSeconds) return
  // 零点后退出重温只是返回祝福页，避免再次触发庆祝音效和烟花。
  if (value === 0 && simulated === null && previousPreview !== null) return
  tick(value)
  if (!value) fireworks.value?.celebrate(true)
})

function syncMotion() { motion.value = !preference.matches }
function syncFullscreen() { full.value = document.fullscreenElement === scene.value }
function onVisibilityChange() {
  if (document.hidden) stopPreview()
}

async function toggleFullscreen() {
  fullscreenError.value = false
  try {
    if (full.value) await document.exitFullscreen()
    else await scene.value?.requestFullscreen()
  } catch {
    fullscreenError.value = true
  }
}

onMounted(() => {
  syncFullscreen()
  preference.addEventListener('change', syncMotion)
  document.addEventListener('fullscreenchange', syncFullscreen)
  document.addEventListener('visibilitychange', onVisibilityChange)
})
onUnmounted(() => {
  window.clearTimeout(previewTimer)
  preference.removeEventListener('change', syncMotion)
  document.removeEventListener('fullscreenchange', syncFullscreen)
  document.removeEventListener('visibilitychange', onVisibilityChange)
})
</script>

<template>
  <main ref="scene" class="celebration" :class="{ still: !motion, arrived, counting }">
    <MidnightLake :motion="motion" :arrived="arrived" />
    <Fireworks ref="fireworks" :motion="motion" :seconds="seconds" @burst="burst" />
    <SpringLanterns />
    <div v-if="arrived && motion" class="sunrise" aria-hidden="true" />

    <header>
      <RouterLink v-if="!standalone" to="/" class="back"><ArrowLeft :size="18" aria-hidden="true" />返回首页</RouterLink>
      <nav aria-label="春节烟花播放设置">
        <button v-if="soundAvailable" type="button" :aria-label="soundOn ? '关闭音效' : '开启音效'"
          :title="soundOn ? '关闭音效' : '开启音效'" @click="toggleSound">
          <Volume2 v-if="soundOn" :size="19" aria-hidden="true" />
          <VolumeX v-else :size="19" aria-hidden="true" />
        </button>
        <button type="button" :aria-label="motion ? '暂停动效' : '开启动效'"
          :title="motion ? '暂停动效' : '开启动效'" @click="motion = !motion">
          <Pause v-if="motion" :size="17" aria-hidden="true" />
          <Play v-else :size="17" aria-hidden="true" />
        </button>
        <button v-if="canExpand" type="button" :aria-label="full ? '退出全屏' : '全屏'"
          :title="full ? '退出全屏' : '全屏'" @click="toggleFullscreen">
          <Minimize v-if="full" :size="18" aria-hidden="true" />
          <Maximize v-else :size="18" aria-hidden="true" />
        </button>
      </nav>
      <span v-if="fullscreenError" role="status">浏览器未允许切换全屏</span>
    </header>

    <section class="center">
      <h1 class="hidden" aria-live="polite" aria-atomic="true">
        {{ preview !== null ? '春节预演 · ' : '' }}2027 {{ arrived ? greeting : countdownTitle }}
      </h1>
      <FinalSeconds v-if="counting" :seconds="seconds" :preview="preview !== null" />
      <div v-else class="title-scene">
        <YearMark class="mark" />
        <div class="caption" aria-hidden="true">
          <i />{{ arrived ? greeting : countdownTitle }}<i />
        </div>
        <template v-if="!arrived">
          <div class="numbers" role="timer" :class="{ long: clock.parts.length === 4 }">
            <div v-for="part in clock.parts" :key="part.unit" class="part">
              <LuminousDigits :digits="part.digits" />
              <small>{{ part.unit }}</small>
            </div>
          </div>
          <time :datetime="SPRING_FESTIVAL_ISO">正月初一 · 北京时间 {{ festivalDate }} 00:00</time>
        </template>
        <p v-else class="wish">愿岁岁有欢喜，年年皆团圆。</p>
      </div>
    </section>

    <footer>
      <button type="button" class="launch" @click="fireworks?.celebrate()">
        <Sparkles :size="18" aria-hidden="true" />放烟花
      </button>
      <button v-if="canPreview" class="preview" type="button" @click="togglePreview">
        <template v-if="preview === null"><CirclePlay :size="18" aria-hidden="true" />{{ arrived ? '重温春节' : '春节预演' }}</template>
        <template v-else><Square :size="15" aria-hidden="true" />结束预演</template>
      </button>
    </footer>
  </main>
</template>

<style scoped>
:global(html:has(.celebration)) { scrollbar-gutter: auto; }
.celebration {
  --gold: #ffe0a1;
  --cream: #fff6e3;
  --ink: #080d23;
  position: relative;
  display: grid;
  grid-template-rows: auto 1fr auto;
  min-height: 100vh;
  min-height: 100dvh;
  overflow: clip;
  isolation: isolate;
  background: var(--ink);
  color: var(--cream);
}
.still :deep(*), .still :deep(*::before), .still :deep(*::after) { animation: none !important; transition: none !important; }
.hidden {
  position: absolute;
  width: 1px;
  height: 1px;
  clip-path: inset(50%);
  overflow: hidden;
}
header, footer, .center { position: relative; pointer-events: none; }
header {
  display: flex;
  align-items: center;
  padding: max(env(safe-area-inset-top), 2.5vh) max(3.5vw, env(safe-area-inset-right)) 0 max(3.5vw, env(safe-area-inset-left));
}
header span { position: absolute; right: 4vw; top: 100%; font-size: .875rem; }
nav {
  margin-left: auto;
  display: flex;
  gap: .25rem;
  border: 1px solid #ffeac937;
  border-radius: 100px;
  background: #211028e6;
}
button, .back {
  pointer-events: auto;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: .52rem;
  min-width: 44px;
  min-height: 44px;
  background: transparent;
  border: 1px solid transparent;
  color: var(--cream);
  border-radius: 100px;
  cursor: pointer;
  transition: color .18s, border-color .18s, background-color .18s, box-shadow .2s, transform .16s;
}
.back { font-size: .9rem; text-shadow: 0 1px 6px var(--ink); }
:is(button, .back):is(:hover, :focus-visible) { background-color: #f3c47722; color: var(--gold); }
:is(button, .back):focus-visible { outline: 2px solid var(--gold); outline-offset: 3px; }
button:active { transform: scale(.96); }
.center {
  align-self: center;
  padding: .5rem .4rem 9svh;
  text-align: center;
  text-shadow: 0 2px 12px var(--ink);
}
.mark {
  display: block;
  margin: auto;
  width: min(82vw, 64vh, 42rem);
}
.caption {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: min(1.25em, 5vw);
  white-space: nowrap;
  margin: 1.5vh 0 4.8vh;
  color: var(--gold);
  font: 500 clamp(1rem, 2.48vh, 1.7rem)/1.2 'Songti SC', SimSun, serif;
  letter-spacing: .5em;
  text-indent: .5em;
}
.caption i {
  position: relative;
  width: min(15vw, 5em);
  height: 1px;
  background: linear-gradient(90deg, transparent, #ffcb6a);
}
.caption i::before, .caption i::after {
  position: absolute;
  content: '';
  width: .28em;
  height: .28em;
  right: 0;
  top: 50%;
  transform: translateY(-50%) rotate(45deg);
  background: #ffe4a7;
  box-shadow: 0 0 9px #ffba5c;
}
.caption i::after { width: .14em; height: .14em; right: .55em; }
.caption i:last-child { transform: scaleX(-1); }
.numbers {
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: min(15.6vw, 11.5vh, 8.5rem);
  font-variant-numeric: lining-nums tabular-nums;
  line-height: 1;
}
.numbers.long { font-size: min(11.6vw, 11vh, 8rem); }
.part {
  position: relative;
  min-width: 1.97em;
  filter: drop-shadow(0 2px 8px #030622) drop-shadow(0 0 12px #ffdb8b38);
}
.part + .part::before, .part + .part::after {
  content: '';
  width: .064em;
  height: .064em;
  background: var(--gold);
  position: absolute;
  left: -.032em;
  top: .21em;
  transform: rotate(45deg);
  box-shadow: 0 0 12px #ffae53b5;
}
.part + .part::after { top: .56em; }
.part small {
  display: block;
  font-size: clamp(.875rem, 1.9vh, 1.25rem);
  margin-top: .82em;
  color: var(--gold);
}
time {
  display: block;
  margin-top: 3.6vh;
  font-size: clamp(.82rem, 1.7vh, 1.1rem);
  letter-spacing: .12em;
  color: var(--cream);
  text-shadow: 0 1px 4px var(--ink), 0 0 12px var(--ink);
}
.arrived .mark { width: min(96vw, 76vh, 52rem); }
.arrived .caption {
  gap: .7em;
  letter-spacing: .37em;
  text-indent: .37em;
  font-size: clamp(1.8rem, min(8vw, 6.7vh), 5rem);
  margin: 2vh 0;
  text-shadow: 0 0 22px #ffac56a8, 0 3px 10px var(--ink);
}
.wish {
  font: clamp(.95rem, 2.3vw, 1.5rem)/1.6 'Songti SC', SimSun, serif;
  letter-spacing: .12em;
  text-wrap: balance;
  margin: 0;
}
footer {
  display: flex;
  justify-content: center;
  gap: .85rem;
  padding: 0 0 max(4.5vh, env(safe-area-inset-bottom));
}
footer button {
  padding: .65rem clamp(1rem, 2.6vw, 1.65rem);
  font-size: .95rem;
  border-color: #ffe1a369;
  color: var(--cream);
  background: linear-gradient(120deg, #77222df5, #380f24ed);
  box-shadow: inset 0 1px #ffe4ae16, 0 4px 18px #0003;
}
.launch {
  color: #381b0e;
  background: linear-gradient(115deg, #ffce87, #fff1c4 48%, #fac680);
  border-color: #fff1c8;
  box-shadow: inset 0 1px #fff8e7, 0 0 24px #ffaf593d;
}
.launch:is(:hover, :focus-visible) { color: #35150b; box-shadow: 0 0 28px #ffaf5973; }
@media (orientation: portrait) {
  .center { padding-bottom: 7svh; }
  .caption { font-size: clamp(1rem, 4.5vw, 1.4rem); }
  .arrived .caption { font-size: 7.6vw; }
  .arrived .caption i { width: 12vw; }
  .celebration :deep(.skiff) { top: 87.5%; left: 83%; }
}
@media (max-height: 40rem) {
  .center :deep(.dial) { width: min(92vw, 62svh); }
}
@media (max-height: 32rem) {
  header { padding-top: .2rem; }
  .center { padding: 0; }
  .caption { margin: .35rem 0 .7rem; font-size: .875rem; }
  .mark { width: 43vh; }
  .arrived .mark { width: 60vh; }
  time, .part small { margin-top: .4rem; }
  footer { padding-bottom: .35rem; }
  footer button { padding-block: .35rem; }
  .center :deep(.dial) { width: min(63svh, 20rem); }
}
@media (prefers-reduced-motion: no-preference) {
  .title-scene { animation: appear .75s ease-out; }
  .arrived .mark { animation: bloom 1.1s cubic-bezier(.12,.76,.18,1); }
  .arrived .caption, .wish { animation: appear 1s ease-out; }
  .sunrise {
    position: absolute;
    inset: 0;
    pointer-events: none;
    background: radial-gradient(ellipse 65% 68% at 50% 75%, #fff1b7, #ff925946 45%, transparent 90%);
    animation: sunrise 2.4s ease-out both;
  }
}
@keyframes appear { from { opacity: .45; transform: translateY(.4rem); } }
@keyframes bloom { from { transform: scale(.65); filter: drop-shadow(0 0 40px #ffe395); } }
@keyframes sunrise { from { opacity: .9; } to { opacity: 0; } }
</style>
