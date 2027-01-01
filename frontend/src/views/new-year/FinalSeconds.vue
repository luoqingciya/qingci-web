<script setup lang="ts">
import LuminousDigits from './LuminousDigits.vue'
defineProps<{ seconds: number, preview: boolean }>()
</script>

<template>
  <div class="dial" role="timer">
    <svg class="rings" viewBox="-200 -200 400 400" aria-hidden="true" fill="none">
      <defs>
        <linearGradient id="ny-ring" x2=".25" y2="1">
          <stop stop-color="#fff3be"/><stop offset=".52" stop-color="#ffb15f"/><stop offset="1" stop-color="#ffead3"/>
        </linearGradient>
      </defs>
      <g stroke="url(#ny-ring)">
        <circle r="154" opacity=".25" />
        <circle r="189" opacity=".34" />
        <circle class="orbit" r="193" stroke-dasharray=".5 6" stroke-width="1.5"/>
        <circle r="123" stroke-dasharray="1 4" opacity=".45"/>
        <circle class="arc" r="154" transform="rotate(-90)" pathLength="10" stroke-dasharray="10"
          :stroke-dashoffset="10 - seconds" stroke-width="3" stroke-linecap="round" />
      </g>
      <g v-once stroke="#ffdb92">
        <path v-for="n in 120" :key="n" :transform="'rotate(' + n * 3 + ')'"
          :d="n % 10 === 0 ? 'M0 -162v-20' : n % 5 ? 'M0 -166v-6' : 'M0 -162v-14'"
          :opacity="n % 5 === 0 ? 1 : .55" :stroke-width="n % 10 ? 1 : 2" />
      </g>
      <g class="sweep" fill="#ffedb6">
        <path v-for="n in 4" :key="n" :transform="'rotate(' + n * 90 + ')'"
          d="M-11 -189Q0 -188 0 -200Q0 -188 11 -189Q0 -188 0 -178Q0 -188 -11 -189Z" />
      </g>
    </svg>
    <small>{{ preview ? '春节预演' : '喜迎羊年' }}</small>
    <strong :key="seconds" class="final">
      <LuminousDigits :digits="String(seconds)" />
    </strong>
    <i aria-hidden="true">丁未年</i>
  </div>
</template>

<style scoped>
.dial {
  display: grid; place-items: center;
  position: relative;
  width: min(94vw, 67svh, 44rem);
  aspect-ratio: 1;
  margin: auto;
  container-type: inline-size;
  background: radial-gradient(circle, #362039b3, #060f2c88 52%, transparent 70%);
}
.rings { position: absolute; width: 100%; inset: 0; }
.sweep, .arc { filter: drop-shadow(0 0 4px #ff8835); }
.arc { transition: stroke-dashoffset .85s ease-out; }
small, i {
  position: absolute;
  font-size: 4.2cqw;
  letter-spacing: .35em;
  text-indent: .35em;
  color: var(--gold);
}
small { top: 21%; }
i { bottom: 19%; font: 4.7cqw 'Songti SC', SimSun, serif; }
.final {
  display: flex; justify-content: center;
  font-size: 39cqw; line-height: 1;
  filter: drop-shadow(0 0 12px #ffbc5199);
}
@media (prefers-reduced-motion: no-preference) {
  .orbit { animation: spin 30s linear infinite; }
  .sweep { animation: spin 16s linear infinite reverse; }
  .final { animation: pulse 1s cubic-bezier(.16,.78,.21,1) both; }
  .final::before {
    content: ''; position: absolute; border-radius: 50%;
    width: 54cqw; height: 54cqw; top: 50%;
    box-shadow: inset 0 0 26px #ffcf8180;
    animation: ripple 1s ease-out both;
  }
}
@keyframes spin { to { transform: rotate(360deg); } }
@keyframes pulse {
  0% { transform: scale(1.35); opacity: .3; }
  38% { transform: scale(1); opacity: 1; }
  100% { transform: scale(.92); }
}
@keyframes ripple {
  from { transform: translateY(-50%) scale(.5); opacity: .8; }
  to { transform: translateY(-50%) scale(1.8); opacity: 0; }
}
</style>
