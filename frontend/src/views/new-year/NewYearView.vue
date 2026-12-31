<script setup lang="ts">
import { ArrowLeft, Maximize, Minimize, Pause, Play, Sparkles } from '@lucide/vue'
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'

import LakeNight from '../../components/LakeNight.vue'
import { useNewYear } from '../../composables/useNewYear'
import { setPageMeta } from '../../composables/usePageMeta'
import Fireworks from './Fireworks.vue'
import YearMark from './YearMark.vue'

const clock = useNewYear()
const arrived = computed(() => clock.value.seconds === 0)
const fireworks = ref<InstanceType<typeof Fireworks>>()
const preference = window.matchMedia('(prefers-reduced-motion: reduce)')
const motion = ref(!preference.matches)
const full = ref(false)
const scene = ref<HTMLElement>()
const canExpand = document.fullscreenEnabled
const fullscreenError = ref(false)
const standalone = location.protocol === 'file:'

watch(arrived, value => {
  setPageMeta({ title: value ? '2027 新年快乐' : '2027 跨年倒计时' })
  if (value) fireworks.value?.celebrate()
}, { immediate: true })

function syncMotion() { motion.value = !preference.matches }
function syncFullscreen() { full.value = document.fullscreenElement === scene.value }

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
})
onUnmounted(() => {
  preference.removeEventListener('change', syncMotion)
  document.removeEventListener('fullscreenchange', syncFullscreen)
})
</script>

<template>
  <main ref="scene" class="celebration" :class="{ still: !motion }">
    <LakeNight />
    <Fireworks ref="fireworks" :motion="motion" />

    <header>
      <RouterLink v-if="!standalone" to="/" class="back"><ArrowLeft :size="18" aria-hidden="true" />返回首页</RouterLink>
      <button type="button" class="motion" :aria-label="motion ? '暂停动效' : '开启动效'"
        :title="motion ? '暂停动效' : '开启动效'" @click="motion = !motion">
        <Pause v-if="motion" :size="18" aria-hidden="true" />
        <Play v-else :size="18" aria-hidden="true" />
      </button>
      <button v-if="canExpand" type="button" :aria-label="full ? '退出全屏' : '全屏'"
        :title="full ? '退出全屏' : '全屏'" @click="toggleFullscreen">
        <Minimize v-if="full" :size="19" aria-hidden="true" />
        <Maximize v-else :size="19" aria-hidden="true" />
      </button>
      <span v-if="fullscreenError" role="status">浏览器未允许切换全屏</span>
    </header>

    <section class="center">
      <h1 aria-live="polite" aria-atomic="true">
        <YearMark class="mark" />
        <span class="hidden">2027</span>
        <span class="caption">{{ arrived ? '新年快乐' : '跨年倒计时' }}</span>
      </h1>
      <template v-if="!arrived">
        <div class="numbers" role="timer" :class="{ long: clock.parts.length === 4 }">
          <template v-if="clock.seconds > 10">
            <div v-for="part in clock.parts" :key="part.unit" class="part">
              <span :key="part.value">{{ part.digits }}</span>
              <small>{{ part.unit }}</small>
            </div>
          </template>
          <strong v-else :key="clock.seconds" class="final">{{ clock.seconds }}<span class="hidden">秒</span></strong>
        </div>
        <time datetime="2027-01-01T00:00:00+08:00">北京时间 · 1 月 1 日 00:00</time>
      </template>
      <p v-else class="wish">愿新岁如灯，照亮你想走的路。</p>
    </section>

    <footer>
      <button type="button" class="launch" @click="fireworks?.celebrate()">
        <Sparkles :size="18" aria-hidden="true" />放烟花
      </button>
    </footer>
  </main>
</template>

<style scoped>
:global(html:has(.celebration)) { scrollbar-gutter: auto; }
.celebration {
  --gold: #ffde9f;
  --cream: #fff5df;
  --ink: #090f20;
  position: relative;
  display: grid;
  grid-template-rows: auto 1fr auto;
  min-height: 100vh;
  min-height: 100dvh;
  overflow: clip;
  background: var(--ink);
  color: var(--cream);
}
.celebration :deep(.night) {
  background: radial-gradient(ellipse 56% 30% at 50% 81%, #ffb57d94, transparent),
    radial-gradient(ellipse 40% 44% at 89% 41%, #8b415332, transparent),
    linear-gradient(#070c1c, #121c39 45%, #413555 68%, #ac746b 80%, #090d16 89%);
}
.celebration :deep(.moon) { width: clamp(4rem, 8vw, 9rem); left: 70%; top: 14%; }
.celebration :deep(.boat) { left: 65%; }
.still :deep(*), .still :deep(*::after) { animation: none !important; }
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
  gap: .5rem;
  padding: max(env(safe-area-inset-top), 2.5vh) 3.6vw 0;
}
header span { position: absolute; right: 4vw; top: 100%; font-size: .875rem; }
button, .back {
  pointer-events: auto;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: .55rem;
  min-width: 44px;
  min-height: 44px;
  background: #141c3173;
  border: 1px solid #ffdfa838;
  color: var(--cream);
  border-radius: 100px;
  cursor: pointer;
  transition: color .18s, border-color .18s, background .18s;
}
.back { background: transparent; border-color: transparent; font-size: .9rem; }
.motion { margin-left: auto; }
:is(button, .back):is(:hover, :focus-visible) {
  background: #f3c47718;
  color: var(--gold);
  border-color: currentColor;
}
:is(button, .back):focus-visible { outline: 2px solid var(--gold); outline-offset: 3px; }
.center {
  align-self: center;
  text-align: center;
  padding: 1rem .5rem 10svh;
  text-shadow: 0 2px 16px var(--ink);
}
h1 { margin: 0; font-size: inherit; line-height: 1; font-weight: 500; }
.mark {
  display: block;
  margin: auto;
  width: min(72vw, 52vh, 34rem);
  filter: drop-shadow(0 0 16px #ffb8502e);
}
.caption {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 1em;
  margin: clamp(.5rem, 1.6vh, 1.4rem) 0 clamp(1rem, 3.4vh, 2.6rem);
  color: var(--gold);
  font-size: clamp(1rem, 2.45vh, 1.6rem);
  letter-spacing: .48em;
  text-indent: .48em;
}
.caption::before, .caption::after {
  content: '';
  width: min(13vw, 5em);
  height: 1px;
  background: linear-gradient(90deg, transparent, var(--gold));
}
.caption::after { transform: scaleX(-1); }
.numbers {
  display: flex;
  align-items: center;
  justify-content: center;
  font-family: Georgia, 'Times New Roman', serif;
  font-size: min(16vw, 13.2vh, 9rem);
  line-height: 1;
  font-variant-numeric: lining-nums tabular-nums;
}
.numbers.long { font-size: min(12vw, 12vh, 8rem); }
.part { position: relative; width: 1.65em; }
.part + .part::before, .part + .part::after {
  content: '';
  width: .065em;
  height: .065em;
  border-radius: 50%;
  background: var(--gold);
  position: absolute;
  left: -.0325em;
  top: .36em;
  box-shadow: 0 0 14px #ffae537a;
}
.part + .part::after { top: .67em; }
.part span { display: block; }
.part small {
  display: block;
  font-size: clamp(.875rem, 2vh, 1.35rem);
  font-family: var(--font-sans);
  margin-top: .65em;
  color: var(--gold);
}
.final { font-size: 1.58em; font-weight: inherit; }
time {
  display: block;
  margin-top: clamp(1.5rem, 5vh, 4rem);
  font-size: clamp(.82rem, 1.7vh, 1.1rem);
  letter-spacing: .1em;
  color: #fff2db;
  text-shadow: 0 1px 4px var(--ink), 0 0 15px var(--ink);
}
.wish {
  font-size: clamp(1rem, 3.6vw, 2.4rem);
  letter-spacing: .12em;
  text-wrap: balance;
}
footer { text-align: center; padding: 0 0 max(4vh, env(safe-area-inset-bottom)); }
.launch {
  padding: .65rem 1.6rem;
  font-size: .95rem;
  color: var(--gold);
  border-color: #ffd68b80;
  background: linear-gradient(115deg, #463332bf, #1b2034bf);
  box-shadow: inset 0 1px 0 #ffe4ae16, 0 4px 18px #0003;
}
@media (max-width: 42rem) {
  .celebration :deep(.moon) { left: 76%; top: 16%; }
  .celebration :deep(.boat) { left: 78%; }
  .center { padding-bottom: 8svh; }
}
@media (max-height: 32rem) {
  header { padding-top: .35rem; }
  .center { padding: 0; }
  .caption { margin: .2rem 0 .45rem; font-size: .875rem; }
  .mark { width: 42vh; }
  time { margin-top: .65rem; }
  footer { padding-bottom: .4rem; }
}
@media (prefers-reduced-motion: no-preference) {
  .part span { animation: tick .22s ease-out; }
  .final { animation: count .8s ease-out; }
  .wish { animation: count 1.2s ease-out; }
}
@keyframes tick { from { opacity: .68; transform: translateY(-.035em); } }
@keyframes count { from { opacity: .4; transform: scale(.86); } }
</style>
