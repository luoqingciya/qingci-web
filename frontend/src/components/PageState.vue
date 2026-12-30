<script setup lang="ts">
/** 页面级状态保持内联；仅明显等待才出现静态骨架，不制造短请求闪烁。 */
import { onBeforeUnmount, ref, watch, type Component } from 'vue'

const props = withDefaults(defineProps<{
  kind: 'loading' | 'error' | 'empty'
  list?: boolean
  title: string
  description?: string
  actionLabel?: string
  icon?: Component
}>(), { description: '', actionLabel: '' })
const emit = defineEmits<{ action: [] }>()
const showSkeleton = ref(false)
let timer: ReturnType<typeof setTimeout> | undefined
watch(() => props.kind, (kind) => {
  clearTimeout(timer)
  showSkeleton.value = false
  if (kind === 'loading') timer = setTimeout(() => { showSkeleton.value = true }, 180)
}, { immediate: true })
onBeforeUnmount(() => clearTimeout(timer))
</script>

<template>
  <section class="page-state" :class="['page-state--' + kind, { 'page-state--list': list && kind === 'loading' }]" :aria-busy="kind === 'loading'">
    <div v-if="list && showSkeleton" aria-hidden="true" class="placeholders">
      <div v-for="n in 4" :key="n"><i></i><i></i><i></i></div>
    </div>
    <div v-if="icon" class="state-art" aria-hidden="true">
      <component :is="icon" :size="35" :stroke-width="1.45" />
    </div>
    <div :role="kind === 'error' ? 'alert' : 'status'" aria-atomic="true">
      <p class="page-state__title">{{ title }}</p>
      <p v-if="description" class="page-state__description">{{ description }}</p>
    </div>
    <div v-if="showSkeleton && !list" class="page-state__skeleton" aria-hidden="true">
      <span /><span /><span />
    </div>
    <button v-if="actionLabel && kind !== 'loading'" class="button" type="button" @click="emit('action')">
      {{ actionLabel }}
    </button>
  </section>
</template>

<style scoped>
.page-state.page-state--list {
  position: relative;
  min-height: max(32rem, 85svh);
  justify-items: stretch;
  display: block;
  text-align: left;
  padding-inline: 0;
}
.page-state--list > [role=status] { position:absolute; top:0; left:0; font-size:.875rem; }
.placeholders { display: grid; gap: 1.5rem; margin-top: 3rem; }
.placeholders > div { display: grid; gap: .85rem; padding-bottom:1.5rem; border-bottom:1px solid var(--color-border); }
.placeholders i { border-radius:.35rem; height:.75rem; background:var(--color-surface-elevated); }
.placeholders i:first-child { height:1.25rem; width:55%; }
.placeholders i:last-child { width:72%; }
@media (min-width: 52rem) { .placeholders {grid-template-columns:1fr 1fr} }
/* 空态 / 错误态在页面里是**独立的一段**，不是列表的补充说明。
   改版前它贴左上角、只有 8rem 高，整页只剩一条错误时看着像渲染失败。
   现在居中并给足留白，它才像一个「状态」。 */
.page-state {
  display: grid;
  align-content: center;
  justify-items: center;
  gap: 0.85rem;
  min-height: 14rem;
  padding: 2.5rem 1rem;
  text-align: center;
}

.page-state__title {
  margin: 0;
  font-size: var(--text-lg);
  font-weight: 600;
}

.page-state__description {
  max-width: 32rem;
  margin: 0.4rem 0 0;
  font-size: var(--text-sm);
  line-height: 1.75;
}

.page-state__skeleton {
  display: grid;
  gap: 0.6rem;
  width: min(100%, 30rem);
}

.page-state__skeleton span {
  display: block;
  height: 0.7rem;
}

.page-state__skeleton span:nth-child(2) {
  width: 85%;
}

.page-state__skeleton span:nth-child(3) {
  width: 65%;
}

.state-art {
  position:relative; display:grid; place-items:center; width:5.25rem; aspect-ratio:1;
  color:var(--color-accent); margin:1rem 0 .7rem;
  border:1px solid var(--color-accent-border); border-radius:50%;
  background:radial-gradient(circle, var(--color-accent-soft),transparent);
  box-shadow:0 0 70px 8px var(--color-accent-soft);
}
.state-art::before, .state-art::after { content:""; position:absolute; }
.state-art::before { inset:-.6rem; border-radius:50%; border:1px dashed var(--color-accent-border); opacity:.6; }
.state-art::after {
  top:0; right:-.3rem; width:1.15rem; height:1.2rem; background:var(--color-accent-2);
  clip-path:polygon(50% 0,61% 39%,100% 50%,61% 61%,50% 100%,39% 61%,0 50%,39% 39%);
}
@media(prefers-reduced-motion:no-preference) {
  .state-art::before { animation:orbit .9s var(--ease-out); }
}
@keyframes orbit { from { opacity:0; transform:scale(.8) rotate(-24deg); } }

@media(prefers-reduced-motion:no-preference) {
  .page-state__skeleton span { animation:loading-fade 1.45s ease-in-out 3; }
  .page-state__skeleton span:nth-child(2) { animation-delay:.12s; }
  .page-state__skeleton span:nth-child(3) { animation-delay:.24s; }
}
@keyframes loading-fade { 50% {opacity:.35;} }
</style>
