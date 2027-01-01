<script setup lang="ts">
import { useId } from 'vue'

const id = useId()
</script>

<template>
  <div class="lanterns" aria-hidden="true">
    <div v-for="side in ['left', 'right']" :key="side" class="lantern" :class="side">
      <svg viewBox="-52 0 104 158" fill="none">
        <defs>
          <radialGradient :id="id + side" cx=".5" cy=".42" r=".58">
            <stop stop-color="#ff9b46"/>
            <stop offset=".46" stop-color="#ef4221"/>
            <stop offset=".82" stop-color="#b71121"/>
            <stop offset="1" stop-color="#6d0c20"/>
          </radialGradient>
          <linearGradient :id="id + side + 'gold'">
            <stop stop-color="#cd7832"/>
            <stop offset=".45" stop-color="#ffe8a1"/>
            <stop offset="1" stop-color="#d27831"/>
          </linearGradient>
        </defs>
        <g :fill="'url(#' + id + side + 'gold)'">
          <circle cy="4" r="4"/>
          <rect x="-21" y="8" width="42" height="9" rx="3"/>
          <rect x="-21" y="81" width="42" height="8" rx="3"/>
        </g>
        <ellipse cy="49" rx="49" ry="36" :fill="'url(#' + id + side + ')'" stroke="#ffaf54" stroke-width="1.2"/>
        <g stroke="#ffbb58" stroke-width="1.1" opacity=".78">
          <ellipse cy="49" rx="39" ry="36"/>
          <ellipse cy="49" rx="24" ry="36"/>
          <path d="M-37 26Q0 14 37 26M-37 72Q0 84 37 72"/>
        </g>
        <!-- 金箔春字，用同一组笔画避免小尺寸下因字体替换而变形。 -->
        <path d="M-13 35H13M-11 41H11M-17 47H17M1 30Q-1 51-18 57M6 47Q11 54 18 56M-9 54H9V68H-9ZM-9 61H9"
          stroke="#fff1a9" stroke-linecap="round" stroke-linejoin="round" stroke-width="3.2"/>
        <g class="tassel">
          <path d="M0 89V111M0 91L8 99L0 107L-8 99Z" stroke="#ffd478" stroke-width="2"/>
          <circle cy="99" r="4" fill="#ff5c32"/>
          <path d="M-4 112H4L7 153L0 157L-7 153Z" fill="#d22c24"/>
          <path d="M0 113V157M-3 113L-5 151M3 113L5 151" stroke="#ff9554" stroke-width="1.4"/>
          <rect x="-5" y="109" width="10" height="6" rx="2" fill="#ffdb84"/>
        </g>
      </svg>
    </div>
  </div>
</template>

<style scoped>
.lanterns { position: absolute; inset: 0; overflow: hidden; pointer-events: none; }
.lantern {
  position: absolute;
  top: 0;
  width: min(8.5vw, 12svh, 8rem);
  transform-origin: top center;
}
.left { left: 12%; }
.right { right: 12%; }
.lantern::before {
  content: '';
  display: block;
  height: max(4.5rem, 10svh);
  margin: auto;
  width: 1px;
  background: linear-gradient(#a94927, #ffbd65);
}
svg {
  display: block;
  overflow: visible;
  filter: drop-shadow(0 0 .9rem #ff401c85) drop-shadow(0 0 2rem #ff521745);
}
@media (max-width: 80rem), (orientation: portrait) {
  /* 挂绳经过顶栏时淡出，避免细线穿过返回文字或音效图标。 */
  .lantern::before { background: linear-gradient(transparent 55%, #ffbd65); }
  .left { left: 8%; }
  .right { right: 8%; }
}
@media (orientation: portrait) {
  .lantern { width: min(12vw, 7.2svh); }
  .left { left: 5%; }
  .right { right: 5%; }
}
@media (max-height: 32rem) {
  .lantern::before { height: 3.5rem; }
}
@media (prefers-reduced-motion: no-preference) {
  .lantern { animation: sway 5s ease-in-out infinite alternate; }
  .right { animation-delay: -4s; }
  .tassel { transform-origin: 50% 56%; animation: sway 2.5s ease-in-out infinite alternate-reverse; }
}
@keyframes sway {
  from { transform: rotate(-3deg); }
  to { transform: rotate(3deg); }
}
</style>
