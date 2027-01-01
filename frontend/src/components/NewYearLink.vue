<script setup lang="ts">
import { ChevronRight } from '@lucide/vue'
import { festivalDate, useNewYear } from '../composables/useNewYear'

const props = defineProps<{ inView: boolean }>()
const clock = useNewYear(() => props.inView)
</script>

<template>
  <RouterLink v-if="clock.showOnHome" class="new-year" to="/2027" :title="`北京时间 2027 年 ${festivalDate}零点 · 正月初一`">
    <svg width="18" height="22" viewBox="0 0 20 26" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" aria-hidden="true">
      <ellipse cx="10" cy="11" rx="8.5" ry="7.5" fill="#ce352b"/>
      <ellipse cx="10" cy="11" rx="4.5" ry="7.5"/>
      <path d="M10 1v2m-4 0h8M6 19h8m-4 0v6m-2-3v2m4-2v2"/>
    </svg>
    <template v-if="clock.seconds">
      <span><span class="year">2027 </span>春节倒计时</span>
      <span class="remaining"><span role="timer">{{ clock.compact }}</span><ChevronRight :size="16" aria-hidden="true" /></span>
    </template>
    <template v-else>春节快乐，去放烟花<ChevronRight :size="16" aria-hidden="true" /></template>
  </RouterLink>
</template>

<style scoped>
.new-year {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-wrap: wrap;
  gap: .5rem;
  min-height: 44px;
  max-width: 100%;
  margin-bottom: 1rem;
  padding: .45rem .75rem .45rem 1rem;
  font-size: clamp(.8125rem, 3.6vw, .9rem);
  color: #ffdfa6;
  background: linear-gradient(115deg, #79242af5, #32162beb);
  border: 1px solid #ecc38566;
  border-radius: var(--radius-pill);
  box-shadow: inset 0 1px #fff1cf12, 0 4px 28px #08081b30;
  transition: border-color .2s, box-shadow .2s;
}
.remaining {
  display: inline-flex;
  align-items: center;
  gap: .35rem;
  white-space: nowrap;
}
.remaining span {
  font-family: var(--font-mono);
  font-variant-numeric: tabular-nums;
  color: #fff5e6;
}
@media (max-width: 24rem) {
  .new-year { gap: .35rem; padding-inline: .6rem .4rem; }
  .year { display: none; }
}
.new-year:is(:hover, :focus-visible) {
  border-color: currentColor;
  box-shadow: 0 0 24px #ffbd6d24;
}
</style>
