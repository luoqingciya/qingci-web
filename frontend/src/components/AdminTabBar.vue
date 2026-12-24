<script setup lang="ts">
import { onMounted, onUnmounted, onUpdated, ref } from 'vue'

const bar = ref<HTMLDivElement>()
let observer: ResizeObserver | undefined

// 选中背景独立于按钮布局，变更标签或计数时跟随实际尺寸和换行位置。
function align() {
  const root = bar.value
  const current = root?.querySelector<HTMLElement>('[aria-selected=true], [aria-pressed=true]')
  if (!root || !current) return
  root.style.setProperty('--tab-x', current.offsetLeft + 'px')
  root.style.setProperty('--tab-y', current.offsetTop + 'px')
  root.style.setProperty('--tab-w', current.offsetWidth + 'px')
  root.style.setProperty('--tab-h', current.offsetHeight + 'px')
}
onMounted(() => {
  align()
  observer = new ResizeObserver(align)
  const root = bar.value
  if (!root) return
  observer.observe(root)
  for (const tab of root.children) observer.observe(tab)
})
onUpdated(align)
onUnmounted(() => observer?.disconnect())
</script>

<template>
  <div ref="bar" class="form-tabs"><slot /></div>
</template>

<style scoped>
/* 跨断点时，旧位置不能在过渡期间撑宽页面。预留焦点环的空间。 */
.form-tabs { position:relative; isolation:isolate; overflow:clip; overflow-clip-margin:5px; }
.form-tabs::before {
  content:''; position:absolute; left:0; top:0; pointer-events:none; z-index:-1;
  transform:translate(var(--tab-x,0),var(--tab-y,0)); width:var(--tab-w,0); height:var(--tab-h,0);
  border-radius:var(--radius-sm); background:var(--color-accent-soft);
  box-shadow:inset 0 0 0 1px color-mix(in srgb,var(--color-accent) 20%,transparent);
}
@media(prefers-reduced-motion:no-preference) {
  .form-tabs::before { transition:transform .23s var(--ease-out), width .23s var(--ease-out), height .2s; }
}
</style>
