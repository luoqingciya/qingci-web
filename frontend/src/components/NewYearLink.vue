<script setup lang="ts">
import { ChevronRight, Sparkles } from '@lucide/vue'
import { useNewYear } from '../composables/useNewYear'

const props = defineProps<{ inView: boolean }>()
const clock = useNewYear(() => props.inView)
</script>

<template>
  <RouterLink v-if="clock.showOnHome" class="new-year" to="/2027" title="北京时间 2027 年 1 月 1 日零点">
    <Sparkles :size="16" aria-hidden="true" />
    <template v-if="clock.seconds">
      2027 跨年倒计时
      <span role="timer">{{ clock.compact }}</span>
    </template>
    <template v-else>2027 新年快乐，去放烟花</template>
    <ChevronRight :size="16" aria-hidden="true" />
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
  background: linear-gradient(115deg, #332837e0, #171b2ce0);
  border: 1px solid #ecc38566;
  border-radius: var(--radius-pill);
  box-shadow: inset 0 1px #fff1cf12, 0 4px 28px #08081b30;
  transition: border-color .2s, box-shadow .2s;
}
.new-year span {
  font-family: var(--font-mono);
  font-variant-numeric: tabular-nums;
  color: #fff5e6;
}
.new-year:is(:hover, :focus-visible) {
  border-color: currentColor;
  box-shadow: 0 0 24px #ffbd6d24;
}
</style>
