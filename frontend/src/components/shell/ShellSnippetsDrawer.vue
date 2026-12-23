<script setup lang="ts">
/**
 * 终端快捷命令抽屉：支持搜索、分类筛选、一键执行/填入与自定义命令 CRUD。
 */
import { computed, onMounted, reactive, ref } from 'vue'

import { useShellSnippets, type ShellSnippet } from '../../composables/useShellSnippets'
import { useToast } from '../../composables/useToast'

const props = defineProps<{
  connected: boolean
}>()

const emit = defineEmits<{
  run: [command: string, autoEnter: boolean]
  close: []
}>()

const toast = useToast()
const { snippets, syncing, syncFromServer, addSnippet, updateSnippet, removeSnippet } = useShellSnippets()

onMounted(() => {
  void syncFromServer()
})

const keyword = ref('')
const category = ref<'all' | 'builtin' | 'custom'>('all')
const autoEnter = ref(true)
const editingId = ref<string | null>(null)
const showForm = ref(false)

const form = reactive({
  name: '',
  command: '',
  description: '',
})

const filtered = computed(() => {
  const kw = keyword.value.trim().toLowerCase()
  return snippets.value.filter((item) => {
    if (category.value !== 'all' && item.category !== category.value) return false
    if (!kw) return true
    return (
      item.name.toLowerCase().includes(kw) ||
      item.command.toLowerCase().includes(kw) ||
      (item.description ?? '').toLowerCase().includes(kw)
    )
  })
})

function openCreate(): void {
  editingId.value = null
  form.name = ''
  form.command = ''
  form.description = ''
  showForm.value = true
}

function openEdit(item: ShellSnippet): void {
  editingId.value = item.id
  form.name = item.name
  form.command = item.command
  form.description = item.description ?? ''
  showForm.value = true
}

async function submitForm(): Promise<void> {
  if (!form.name.trim() || !form.command.trim()) {
    toast.error('请填写名称与命令内容')
    return
  }
  try {
    if (editingId.value) {
      await updateSnippet(editingId.value, form)
      toast.success('已更新快捷命令（已云同步）')
    } else {
      await addSnippet(form)
      toast.success('已保存自定义命令（已云同步）')
    }
    showForm.value = false
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '保存快捷命令失败')
  }
}

async function handleRemove(id: string): Promise<void> {
  try {
    await removeSnippet(id)
    toast.success('已删除快捷命令')
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '删除失败')
  }
}

function handleRun(item: ShellSnippet): void {
  if (!props.connected) {
    toast.error('请先连接终端')
    return
  }
  emit('run', item.command, autoEnter.value)
}
</script>

<template>
  <aside class="side-panel" aria-label="快捷命令">
    <div class="side-panel__head">
      <strong>快捷命令 <small v-if="syncing" class="sync-hint">同步中…</small></strong>
      <div class="side-panel__head-actions">
        <button class="link" type="button" @click="syncFromServer(true)">刷新</button>
        <button class="link" type="button" @click="openCreate">＋ 新增</button>
        <button class="link" type="button" aria-label="关闭快捷命令面板" @click="emit('close')">✕</button>
      </div>
    </div>

    <div class="side-panel__controls">
      <input
        v-model="keyword"
        class="panel-input"
        type="search"
        placeholder="搜索命令或名称…"
        aria-label="搜索快捷命令"
      />
      <div class="filter-row">
        <div class="seg">
          <button
            type="button"
            class="seg__btn"
            :class="{ 'is-active': category === 'all' }"
            @click="category = 'all'"
          >
            全部
          </button>
          <button
            type="button"
            class="seg__btn"
            :class="{ 'is-active': category === 'builtin' }"
            @click="category = 'builtin'"
          >
            常用
          </button>
          <button
            type="button"
            class="seg__btn"
            :class="{ 'is-active': category === 'custom' }"
            @click="category = 'custom'"
          >
            自定义
          </button>
        </div>
        <label class="enter-toggle">
          <input v-model="autoEnter" type="checkbox" />
          <span>回车执行</span>
        </label>
      </div>
    </div>

    <form v-if="showForm" class="snippet-form" @submit.prevent="submitForm">
      <input v-model="form.name" class="panel-input" type="text" placeholder="名称（如：查看博客日志）" required />
      <textarea
        v-model="form.command"
        class="panel-input mono"
        rows="2"
        placeholder="命令内容，如 tail -n 100 /var/log/nginx/error.log"
        required
      />
      <input v-model="form.description" class="panel-input" type="text" placeholder="备注（可选）" />
      <div class="snippet-form__actions">
        <button class="button button--sm" type="button" @click="showForm = false">取消</button>
        <button class="button button--sm button--primary" type="submit">保存</button>
      </div>
    </form>

    <ul v-if="filtered.length" class="snippet-list">
      <li v-for="item in filtered" :key="item.id" class="snippet-item">
        <div class="snippet-item__top">
          <span class="snippet-item__name">{{ item.name }}</span>
          <div class="snippet-item__actions">
            <button class="link" type="button" @click="handleRun(item)">
              {{ autoEnter ? '执行' : '填入' }}
            </button>
            <template v-if="item.category === 'custom'">
              <button class="link" type="button" @click="openEdit(item)">改</button>
              <button class="link link--danger" type="button" @click="handleRemove(item.id)">删</button>
            </template>
          </div>
        </div>
        <code class="snippet-item__cmd mono">{{ item.command }}</code>
        <p v-if="item.description" class="snippet-item__desc">{{ item.description }}</p>
      </li>
    </ul>
    <p v-else class="panel-empty">没有匹配的命令片段</p>
  </aside>
</template>

<style scoped>
.side-panel {
  display: flex;
  flex-direction: column;
  width: 21rem;
  min-width: 17rem;
  max-width: 100%;
  border-left: 1px solid rgba(255, 255, 255, 0.08);
  background: var(--color-surface);
  color: var(--color-text);
  overflow: hidden;
}
.side-panel__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0.65rem 0.85rem;
  border-bottom: 1px solid var(--color-border-soft);
  font-size: var(--text-sm);
}
.side-panel__head-actions {
  display: flex;
  align-items: center;
  gap: 0.65rem;
}
.side-panel__controls {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
  padding: 0.65rem 0.85rem;
  border-bottom: 1px solid var(--color-border-soft);
}
.panel-input {
  width: 100%;
  padding: 0.4rem 0.6rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-xs);
  background: var(--color-input);
  color: var(--color-text);
  font-size: var(--text-xs);
}
.filter-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
}
.seg {
  display: inline-flex;
  gap: 0.25rem;
}
.seg__btn {
  padding: 0.2rem 0.45rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-xs);
  background: transparent;
  color: var(--color-text-muted);
  font-size: 0.72rem;
  cursor: pointer;
}
.seg__btn.is-active {
  border-color: var(--color-accent-border);
  background: var(--color-accent-soft);
  color: var(--color-text);
}
.enter-toggle {
  display: inline-flex;
  align-items: center;
  gap: 0.3rem;
  font-size: 0.72rem;
  color: var(--color-text-muted);
  cursor: pointer;
}
.snippet-form {
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
  padding: 0.65rem 0.85rem;
  border-bottom: 1px solid var(--color-border-soft);
  background: rgba(255, 255, 255, 0.02);
}
.snippet-form__actions {
  display: flex;
  justify-content: flex-end;
  gap: 0.45rem;
}
.snippet-list {
  flex: 1;
  margin: 0;
  padding: 0.6rem 0.7rem;
  list-style: none;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}
.snippet-item {
  padding: 0.55rem 0.65rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-sm);
  background: var(--color-input);
}
.snippet-item__top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.4rem;
}
.snippet-item__name {
  font-size: var(--text-xs);
  font-weight: 600;
}
.snippet-item__actions {
  display: inline-flex;
  align-items: center;
  gap: 0.4rem;
  font-size: 0.72rem;
}
.snippet-item__cmd {
  display: block;
  margin-top: 0.35rem;
  font-size: 0.72rem;
  color: var(--color-accent);
  white-space: pre-wrap;
  word-break: break-all;
}
.snippet-item__desc {
  margin: 0.25rem 0 0;
  font-size: 0.7rem;
  color: var(--color-text-dim);
}
.panel-empty {
  padding: 1.5rem 1rem;
  text-align: center;
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}
@media (max-width: 64rem) {
  .side-panel {
    width: 100%;
    min-width: 0;
    max-height: 24rem;
    border-left: none;
    border-top: 1px solid rgba(255, 255, 255, 0.08);
  }
}
</style>
