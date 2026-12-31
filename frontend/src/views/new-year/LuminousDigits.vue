<script setup lang="ts">
import { useId } from 'vue'

defineProps<{ digits: string }>()
const gradient = useId()
// 同一套等宽数字在所有系统上保持轮廓和基线，换秒只动有变化的位。
const paths = [
  'M22 4C10 4 5 13 5 25V43C5 55 10 64 22 64S39 55 39 43V25C39 13 34 4 22 4Z',
  'M7 16L23 5H26V64',
  'M5 22C5 11 12 4 22 4C32 4 39 10 39 20C39 28 33 34 26 40L5 60V63H40',
  'M5 5H37V8L19 30H22C33 30 40 36 40 47C40 57 32 64 22 64C12 64 5 59 4 50',
  'M32 64V5H29L3 44V47H43',
  'M38 5H9L6 33Q13 26 23 26C33 26 40 34 40 45C40 56 33 64 22 64C12 64 6 58 4 51',
  'M37 15C34 7 28 4 22 4C10 4 5 15 5 31V45C5 57 12 64 22 64C32 64 40 56 40 45C40 34 33 27 23 27C12 27 5 35 5 45',
  'M3 5H40V8L14 64',
  'M22 32C13 32 6 27 6 18S13 4 22 4S38 9 38 18S31 32 22 32C11 32 4 38 4 48S11 64 22 64S40 58 40 48S33 32 22 32Z',
  'M7 53C10 61 16 64 22 64C34 64 39 53 39 37V23C39 11 32 4 22 4C12 4 4 12 4 23C4 34 11 41 21 41C32 41 39 33 39 23',
]
</script>

<template>
  <span class="digits">
    <b>{{ digits }}</b>
    <svg v-for="(digit, i) in digits" :key="i + '-' + digit" aria-hidden="true" viewBox="0 0 44 68" fill="none">
      <linearGradient :id="gradient + i" x2=".2" y2="1">
        <stop stop-color="#fff7d4" />
        <stop offset=".45" stop-color="#fff" />
        <stop offset="1" stop-color="#ffd994" />
      </linearGradient>
      <path :d="paths[Number(digit)]" :stroke="'url(#' + gradient + i + ')'" stroke-width="5.8" stroke-linejoin="round" />
    </svg>
  </span>
</template>

<style scoped>
.digits { display: inline-flex; gap: .065em; vertical-align: top; position: relative; }
b { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
svg { display: block; width: .54em; height: .835em; overflow: visible; }
@media (prefers-reduced-motion: no-preference) {
  svg { animation: reveal .32s cubic-bezier(.18,.65,.24,1); }
}
@keyframes reveal {
  from { transform: translateY(-.11em) rotateX(24deg); opacity: .35; }
  65% { transform: translateY(.016em); }
}
</style>
