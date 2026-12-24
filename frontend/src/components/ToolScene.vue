<script setup lang="ts">
defineProps<{ scene: 'links' | 'pastes' | 'drops' | 'cron' }>()
</script>

<template>
  <svg aria-hidden="true" viewBox="0 0 240 124" fill="none" stroke="currentColor" stroke-linejoin="round" stroke-linecap="round">
    <!-- 金线山影和水面共用同一条地平线。 -->
    <g stroke-width=".8">
      <circle cx="120" cy="61" r="51" opacity=".18" />
      <circle cx="120" cy="61" r="42" opacity=".16" fill="currentColor" fill-opacity=".18" />
      <path d="M0 86 27 73 41 78 65 62 91 81 122 95 146 87 184 61 200 73 212 68 240 82V101H0" fill="#252938" stroke-opacity=".32" />
      <path d="M0 93 19 81 47 90 74 79 113 99 143 94 166 81 176 84 210 72 240 87V103H0" fill="#151a28" stroke-opacity=".64" />
      <path d="m47 90 26-7-10 6m103-8-13 11 10-4m47-16-18 12 14-6" opacity=".46" />
      <path d="M20 103h199m-176 5h36m-8 5h26m63-4h38m-59 5h27" opacity=".33" />
      <path d="M92 104h55m-47 5h31m-17 5h24m-31 5h11" opacity=".8" />
    </g>
    <path fill="currentColor" stroke="none" d="m44 41 1.2 4.5L49 47l-3.8 1.2L44 53l-1.3-4.8L39 47l3.7-1.5ZM178 22l1 3 3 1-3 1-1 3-1-3-3-1 3-1Z" />
    <path d="M62 27h.6m-32 5h.3m169 14h.7M84 19h.1m73 11h.3" stroke-width="2" opacity=".5" />
    <g class="symbol" stroke-width="1.6" fill="#252737">
      <g v-if="scene === 'links'">
        <path d="m87 54 65-25-19 46-17-13-11 10 1-13Z" />
        <path d="m106 59 46-30-36 33-11 10m11-10 17 13" fill="currentColor" fill-opacity=".25" />
        <path d="M47 64q5-9 17-6c25 7-7 22-3 9s25-2 34 0" fill="none" stroke-dasharray="3 5" stroke-width="1" />
      </g>
      <g v-else-if="scene === 'pastes'">
        <path d="M98 29h38l9 10v37H98zM135 29v11h10M107 44h18m-18 8h13m-13 8h9" />
        <path d="M128 59v-5a8 8 0 0 1 16 0v5" fill="none" />
        <rect x="123" y="59" width="26" height="21" rx="4" />
        <path d="M136 67v5" stroke-width="3" />
      </g>
      <g v-else-if="scene === 'drops'">
        <path d="m120 29 27 13v27l-27 13-27-13V42Z" />
        <path d="m93 42 27 13 27-13-27-13Z" fill="currentColor" fill-opacity=".17" />
        <path d="M120 55v27m-13-46 26 13v11m-33 5 8 4" />
      </g>
      <g v-else>
        <circle cx="120" cy="55" r="26" />
        <path d="M120 34v3m21 18h-3m-18 21v-3M99 55h3m18-11v11l12 7" />
        <path d="M101 30q22-16 43 3l-1-8m1 8h-8m3 47q-22 16-43-3l1 8m-1-8h8" fill="none" stroke-width="1" />
      </g>
    </g>
  </svg>
</template>

<style scoped>
svg { width:100%; max-width:16rem; mask-image:linear-gradient(90deg,transparent,#000 14%,#000 86%,transparent); }
@media(prefers-reduced-motion:no-preference) {
  .symbol { animation:arrive .45s var(--ease-out); }
}
@keyframes arrive { from { opacity:0; transform:translateY(6px); } }
</style>
