<script setup lang="ts">
import { ref } from 'vue'
import { fetchRevision, fetchRevisions, type PostRevision } from '../api/blog'
import type { PostDetail } from '../api/types'
import { formatDateTime } from '../utils/format'

const props = defineProps<{ id: number; dirty: boolean }>()
const emit = defineEmits<{ restore: [value: PostDetail] }>()
const panel = ref<HTMLDialogElement>()
const rows = ref<PostRevision[]>([])
const preview = ref<PostDetail>()
const error = ref('')
const pending = ref(false)
async function show(version?: number) {
  if (!panel.value?.open) panel.value?.showModal()
  pending.value = true
  error.value = ''
  preview.value = undefined
  try {
    if (version) preview.value = await fetchRevision(props.id, version)
    else rows.value = await fetchRevisions(props.id)
  } catch (e) {
    error.value = e instanceof Error ? e.message : '无法读取版本'
  } finally { pending.value = false }
}
function restore() {
  if (!preview.value || props.dirty) return
  emit('restore', preview.value)
  panel.value?.close()
}
</script>
<template>
  <button type="button" class="link" @click="show()">版本历史</button>
  <dialog ref="panel" class="admin-modal" aria-label="文章版本历史">
    <header><strong>版本历史</strong><button type="button" class="button" @click="panel?.close()">关闭</button></header>
    <p v-if="pending">加载中…</p>
    <p v-else-if="error" role="alert">{{ error }}</p>
    <template v-else-if="preview">
      <h3>{{ preview.title }}</h3>
      <pre>{{ preview.content }}</pre>
      <p>{{ dirty ? '请先保存当前修改，再恢复版本。' : '将替换编辑器内容，手动保存后生效。发布状态不变。' }}</p>
      <button type="button" class="button" @click="preview = undefined">返回历史</button>
      <button type="button" class="button button--primary" :disabled="dirty" @click="restore">恢复到编辑器</button>
    </template>
    <template v-else>
      <p>{{ rows.length ? '保留最近 30 次修改前的内容。' : '暂无历史版本，修改并保存后会在这里保留上一版。' }}</p>
      <button v-for="row in rows" :key="row.id" class="revision" type="button" @click="show(row.id)">
        {{ row.title }} <small>{{ formatDateTime(row.created_at) }} · #{{ row.id }}</small>
      </button>
    </template>
  </dialog>
</template>
<style scoped>
.revision, header { display: flex; align-items: center; gap: .6rem; justify-content: space-between; flex-wrap: wrap; }
.revision { padding: .8rem 0; border: 0; background: none; border-bottom: 1px solid var(--color-border); width: 100%; cursor: pointer; }
.revision:hover { color: var(--color-accent); }
pre { white-space: pre-wrap; overflow-wrap: anywhere; max-height: 45dvh; overflow: auto; background: var(--color-input); padding: 1rem; }
</style>
