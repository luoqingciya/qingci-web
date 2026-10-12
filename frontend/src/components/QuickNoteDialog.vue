<script setup lang="ts">
/**
 * 快速笔记弹层（规划书 10.2）。
 *
 * 全局快捷键 ``Ctrl/Cmd + K`` 唤起；正文支持 Markdown 与 ``#标签``；
 * 打开期间每 30 秒自动保存一次，``Ctrl/Cmd + Enter`` 立即保存并关闭。
 *
 * 首次保存会创建笔记，后续自动保存改为更新同一条，避免每次自动保存都新建记录。
 */
import { onMounted, onUnmounted, ref, watch } from 'vue'

import { createNote, updateNote } from '../api/workspace'

const AUTOSAVE_INTERVAL_MS = 30_000

const open = ref(false)
const content = ref('')
const noteId = ref<number | null>(null)
const savedContent = ref('')
const saving = ref(false)
const error = ref<string | null>(null)
const status = ref<string | null>(null)

let autosaveTimer: number | undefined

function reset(): void {
  content.value = ''
  noteId.value = null
  savedContent.value = ''
  error.value = null
  status.value = null
}

function close(): void {
  open.value = false
}

async function save(closeAfter = false): Promise<void> {
  const text = content.value.trim()
  if (!text) {
    if (closeAfter) close()
    return
  }
  if (text === savedContent.value) {
    if (closeAfter) close()
    return
  }

  saving.value = true
  error.value = null
  try {
    const note = noteId.value
      ? await updateNote(noteId.value, { content: text })
      : await createNote({ content: text })
    noteId.value = note.id
    savedContent.value = text
    status.value = `已保存 ${new Date().toLocaleTimeString()}`
    if (closeAfter) close()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '保存失败'
  } finally {
    saving.value = false
  }
}

function onKeydown(event: KeyboardEvent): void {
  const isK = event.key.toLowerCase() === 'k'
  if ((event.ctrlKey || event.metaKey) && isK) {
    event.preventDefault()
    if (open.value) {
      close()
    } else {
      reset()
      open.value = true
    }
    return
  }
  if (!open.value) return

  if (event.key === 'Escape') {
    event.preventDefault()
    void save(true)
    return
  }
  if ((event.ctrlKey || event.metaKey) && event.key === 'Enter') {
    event.preventDefault()
    void save(true)
  }
}

watch(open, (value) => {
  if (autosaveTimer !== undefined) {
    window.clearInterval(autosaveTimer)
    autosaveTimer = undefined
  }
  if (!value) return
  autosaveTimer = window.setInterval(() => {
    if (content.value.trim()) void save(false)
  }, AUTOSAVE_INTERVAL_MS)
})

onMounted(() => window.addEventListener('keydown', onKeydown))
onUnmounted(() => {
  window.removeEventListener('keydown', onKeydown)
  if (autosaveTimer !== undefined) window.clearInterval(autosaveTimer)
})
</script>

<template>
  <div v-if="open" class="overlay" @click.self="save(true)">
    <div class="dialog" role="dialog" aria-label="快速笔记">
      <div class="dialog__head">
        <span class="dialog__title">快速笔记</span>
        <span class="dialog__hint">Ctrl/⌘ + Enter 保存 · Esc 关闭 · 每 30 秒自动保存</span>
      </div>

      <textarea
        v-model="content"
        class="dialog__input"
        rows="6"
        placeholder="记点什么… 支持 Markdown 与 #标签"
      />

      <p v-if="error" class="dialog__error">{{ error }}</p>
      <p v-else-if="status" class="dialog__status">{{ status }}</p>

      <div class="dialog__actions">
        <button class="button" type="button" :disabled="saving" @click="save(false)">
          {{ saving ? '保存中…' : '保存' }}
        </button>
        <button class="button button--primary" type="button" :disabled="saving" @click="save(true)">
          保存并关闭
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.overlay {
  position: fixed;
  inset: 0;
  z-index: 50;
  display: flex;
  align-items: flex-start;
  justify-content: center;
  padding: 12vh 1.25rem 2rem;
  background: rgba(0, 0, 0, 0.55);
  backdrop-filter: blur(2px);
}

.dialog {
  width: 100%;
  max-width: 34rem;
  padding: 1.1rem;
  border: 1px solid var(--color-border);
  border-radius: 0.6rem;
  background: #14171c;
  box-shadow: 0 18px 48px rgba(0, 0, 0, 0.5);
}

.dialog__head {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  justify-content: space-between;
  gap: 0.5rem;
  margin-bottom: 0.75rem;
}

.dialog__title {
  font-size: 0.9375rem;
  font-weight: 600;
}

.dialog__hint {
  font-size: 0.6875rem;
  color: var(--color-text-muted);
}

.dialog__input {
  width: 100%;
  padding: 0.7rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: rgba(255, 255, 255, 0.03);
  color: var(--color-text);
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-size: 0.875rem;
  line-height: 1.7;
  resize: vertical;
}

.dialog__input:focus {
  outline: none;
  border-color: var(--color-accent);
}

.dialog__error {
  margin: 0.6rem 0 0;
  font-size: 0.8125rem;
  color: #f7768e;
}

.dialog__status {
  margin: 0.6rem 0 0;
  font-size: 0.75rem;
  color: #9ece6a;
}

.dialog__actions {
  display: flex;
  justify-content: flex-end;
  gap: 0.6rem;
  margin-top: 0.9rem;
}

.button {
  padding: 0.4rem 0.95rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: transparent;
  font-size: 0.8125rem;
  cursor: pointer;
}

.button:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.button--primary {
  border-color: var(--color-accent);
  color: var(--color-accent);
}
</style>
