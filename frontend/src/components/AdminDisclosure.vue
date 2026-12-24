<script setup lang="ts">
import { onBeforeUnmount, ref } from 'vue'
import { ChevronDown } from '@lucide/vue'

defineProps<{ label: string }>()
const root = ref<HTMLDetailsElement>()
function close() {
  if (root.value) root.value.open = false
  document.removeEventListener('pointerdown', outside, true)
  document.removeEventListener('focusin', outside)
}
function outside(event: Event) {
  if (root.value && !event.composedPath().includes(root.value)) close()
}
function toggle() {
  if (root.value?.open) {
    const bounds = root.value.getBoundingClientRect()
    const space = innerHeight - bounds.bottom
    const needed = root.value.querySelector('.options')?.scrollHeight ?? 0
    root.value.classList.toggle('above', space < needed + 12 && bounds.top - 64 > space)
    document.addEventListener('pointerdown', outside, true)
    document.addEventListener('focusin', outside)
  } else close()
}
function escape(event: KeyboardEvent) {
  if (!root.value?.open) return
  event.stopPropagation()
  close()
  root.value.querySelector('summary')?.focus()
}
onBeforeUnmount(close)
</script>

<template>
  <details ref="root" class="disclosure" @toggle="toggle" @keydown.esc="escape">
    <summary>{{ label }} <ChevronDown :size="15" aria-hidden="true" /></summary>
    <div class="options"><slot /></div>
  </details>
</template>

<style scoped>
.disclosure { position:relative; font-size:var(--text-sm); }
summary { display:flex; align-items:center; gap:.45rem; list-style:none; color:var(--color-text-secondary);
  min-height:2.35rem; padding:.4rem .7rem; border:1px solid var(--color-border); border-radius:var(--radius-sm);
  cursor:pointer; background:var(--color-surface); }
summary::-webkit-details-marker { display:none; }
summary:hover, details[open] summary { color:var(--color-accent); border-color:var(--color-accent-border); }
.above .options { top: auto; bottom: calc(100% + .4rem); }
details[open] svg { transform:rotate(180deg); }
.options {
  position:absolute; right:0; top:calc(100% + .4rem); z-index:var(--z-dropdown,40);
  background:var(--color-surface-elevated); color:var(--color-text);
  width:max-content; min-width:10rem; max-width:calc(100vw - 2rem); max-height:55dvh; overflow:auto;
  padding:.5rem; border:1px solid var(--color-border); border-radius:var(--radius-md);
  box-shadow:var(--shadow-popover);
}
.options :deep(label) { display:flex; align-items:center; gap:.6rem; padding:.45rem; cursor:pointer; border-radius:var(--radius-sm); }
.options :deep(label:hover) { background:var(--color-hover); }
@media(max-width:60rem) { summary,.options :deep(label) { min-height:44px; } }
</style>
