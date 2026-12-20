<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue'

const keyword = defineModel<string>({ required: true })
defineProps<{ label: string; placeholder: string; filtered: boolean; total?: number }>()
const emit = defineEmits<{ search: []; clear: []; input: [] }>()
const input = ref<HTMLInputElement>()
function focusSearch(event: KeyboardEvent) {
  if (event.key !== '/' || event.isComposing || event.defaultPrevented ||
      event.ctrlKey || event.altKey || event.metaKey || document.querySelector('[aria-modal="true"], dialog[open]')) return
  if (event.target instanceof HTMLElement &&
      (event.target.isContentEditable || event.target.matches('input, textarea, select'))) return
  event.preventDefault()
  input.value?.focus()
}
onMounted(() => window.addEventListener('keydown', focusSearch))
onUnmounted(() => window.removeEventListener('keydown', focusSearch))
</script>

<template>
  <div class="toolbar">
    <form class="search" role="search" @submit.prevent="emit('search')">
      <input ref="input" v-model="keyword" class="input" type="search" maxlength="100"
        :aria-label="label" aria-keyshortcuts="/" :placeholder="placeholder + '（按 / 聚焦）'"
        @input="emit('input')" @search="!keyword && emit('search')" />
      <button class="button" type="submit">搜索</button>
    </form>
    <slot />
    <button v-if="filtered" class="link" type="button" @click="emit('clear')">清除筛选</button>
    <span v-if="total !== undefined" class="total" role="status">共 {{ total }} 条</span>
  </div>
</template>

<style scoped>
.toolbar, .search { display: flex; align-items: center; gap: var(--space-2); }
.toolbar { flex-wrap: wrap; gap: var(--space-3); margin-bottom: var(--space-4); }
.search { flex: 1 1 20rem; min-width: 0; max-width: 30rem; }
.search .input { flex: 1; min-width: 0; }
.total { margin-left: auto; font-size: var(--text-sm); color: var(--color-text-dim); font-variant-numeric: tabular-nums; }
</style>
