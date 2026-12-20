<script setup lang="ts">
defineProps<{
  saving: boolean
  dirty: boolean
  failed: boolean
  savedAt?: string | null
}>()
defineEmits<{ retry: [] }>()
</script>

<template>
  <span role="status" class="save-badge">
    <span v-if="saving" class="save-badge--saving">保存中…</span>
    <button v-else-if="failed" type="button" class="save-retry" @click="$emit('retry')">保存失败，点击重试</button>
    <span v-else-if="dirty" class="save-badge--dirty">未保存</span>
    <span v-else-if="savedAt" class="save-badge--saved">已保存 {{ savedAt }}</span>
  </span>
</template>

<style scoped>
.save-badge:empty { display: none; }
.save-badge {
  font-size: var(--text-xs);
}

.save-badge--saving {
  color: var(--color-text-muted);
}

.save-badge--dirty {
  color: var(--color-warn);
}

.save-badge--dirty::before {
  content: '● ';
  font-size: 0.6em;
}

.save-badge--saved {
  color: var(--color-ok);
}

.save-retry {
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--color-danger);
  font: inherit;
  cursor: pointer;
  text-decoration: underline;
}

</style>
