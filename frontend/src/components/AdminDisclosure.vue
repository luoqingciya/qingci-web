<script setup lang="ts">
import { onBeforeUnmount, ref } from 'vue'
import { ChevronDown, Ellipsis } from '@lucide/vue'
import { positionFixedPanel } from '../utils/floatingPanel'

const props = defineProps<{ label: string; actions?: boolean; compact?: boolean }>()
const root = ref<HTMLDetailsElement>()
const panel = ref<HTMLDivElement>()

function close() {
  panel.value?.hidePopover?.()
  if (root.value) root.value.open = false
  document.removeEventListener('pointerdown', outside, true)
  document.removeEventListener('focusin', outside)
  document.removeEventListener('scroll', onScroll, true)
  window.removeEventListener('resize', position)
}
function outside(event: Event) {
  if (root.value && !event.composedPath().includes(root.value)) close()
}
function onScroll(event: Event) {
  // 滚动列表时收起，允许长菜单自身滚动。
  if (event.target instanceof Node && event.target.contains(root.value ?? null)) close()
}
function position() {
  const el = panel.value
  if (!root.value?.open || !el?.isConnected) return
  el.style.removeProperty('width')
  positionFixedPanel(el, root.value.getBoundingClientRect(), el.offsetWidth, window.innerHeight * .55, 'end')
}
function toggle() {
  if (!root.value?.open) return close()
  // 顶层弹出避免被表格滚动容器裁切。旧浏览器仍使用固定定位。
  panel.value?.showPopover?.()
  position()
  document.addEventListener('pointerdown', outside, true)
  document.addEventListener('focusin', outside)
  document.addEventListener('scroll', onScroll, true)
  window.addEventListener('resize', position)
}
function dismiss() {
  close()
  root.value?.querySelector('summary')?.focus({ preventScroll: true })
}
function onAction(event: MouseEvent) {
  // 在子项打开对话框前还原焦点，对话框关闭后即可回到原行。
  if (props.actions && event.target instanceof Element && event.target.closest('button:enabled, a[href]')) dismiss()
}
function escape(event: KeyboardEvent) {
  if (!root.value?.open) return
  event.stopPropagation()
  dismiss()
}
onBeforeUnmount(close)
</script>

<template>
  <details ref="root" class="disclosure" :class="{ 'disclosure--actions': actions }" @toggle.self="toggle" @keydown.esc="escape">
    <summary v-if="compact" class="compact" :aria-label="label" :title="label"><Ellipsis :size="19" aria-hidden="true" /></summary>
    <summary v-else>{{ label }} <ChevronDown :size="15" aria-hidden="true" /></summary>
    <div ref="panel" class="options" popover="manual" @click.capture="onAction"><slot /></div>
  </details>
</template>

<style scoped>
.disclosure { position:relative; font-size:var(--text-sm); }
summary { display:flex; align-items:center; gap:.45rem; list-style:none; color:var(--color-text-secondary);
  min-height:2.35rem; padding:.4rem .7rem; border:1px solid var(--color-border); border-radius:var(--radius-sm);
  cursor:pointer; background:var(--color-surface); }
summary.compact { justify-content:center; min-width:var(--tap-size); padding:.45rem; border-color:transparent; background:transparent; }
summary.compact:hover, details[open] summary.compact { background:var(--color-hover); }
summary::-webkit-details-marker { display:none; }
summary:hover, details[open] summary { color:var(--color-accent); border-color:var(--color-accent-border); }
details[open] summary:not(.compact) svg { transform:rotate(180deg); }
.options {
  position:fixed; inset:auto; margin:0; z-index:var(--z-dropdown,40);
  background:var(--color-surface-elevated); color:var(--color-text);
  width:max-content; min-width:min(10rem, 100vw - 24px); max-width:calc(100vw - 24px);
  overflow:auto; overscroll-behavior:contain; white-space:normal; text-align:left; font:inherit;
  padding:.5rem; border:1px solid var(--color-border); border-radius:var(--radius-md);
  box-shadow:var(--shadow-popover);
}
.disclosure--actions summary { white-space:nowrap; }
.disclosure--actions .options :deep(button) {
  display:flex; align-items:center; gap:.65rem; width:100%; text-align:left; padding:.55rem .65rem;
  background:none; border:0; border-radius:var(--radius-sm); cursor:pointer;
  font:inherit; min-height:var(--tap-size);
}
.disclosure--actions .options :deep(button:not(.is-danger)) { color:var(--color-text); }
.disclosure--actions .options :deep(button.is-danger) { color:var(--color-danger); margin-top:.55rem; position:relative; }
.disclosure--actions .options :deep(button.is-danger)::before {
  content:''; position:absolute; left:.45rem; right:.45rem; top:-.3rem; height:1px; background:var(--color-border-soft);
}
.disclosure--actions .options :deep(button svg) { flex:none; width:1rem; height:1rem; opacity:.88; }
.disclosure--actions .options :deep(.related) { padding:.25rem .65rem; margin:0; }
.disclosure--actions .options :deep(button:enabled:hover) { background:var(--color-hover); }
.options :deep(label) { display:flex; align-items:center; gap:.6rem; padding:.45rem; cursor:pointer; border-radius:var(--radius-sm); }
.options :deep(label:hover) { background:var(--color-hover); }
@media(max-width:60rem) { summary,.options :deep(label) { min-height:44px; } }
</style>
