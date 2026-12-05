<script setup lang="ts">
/**
 * 快速笔记弹层（规划书 10.2）。
 *
 * 全局快捷键 ``Ctrl/Cmd + K`` 唤起；正文支持 Markdown 与 ``#标签``；
 * 打开期间每 30 秒自动保存一次，``Ctrl/Cmd + Enter`` 立即保存并关闭。
 *
 * 首次保存会创建笔记，后续自动保存改为更新同一条，避免每次自动保存都新建记录。
 */
import { nextTick, onMounted, onUnmounted, ref, watch } from 'vue'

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
const inputRef = ref<HTMLTextAreaElement | null>(null)

/** 只有**保存成功**之后才清空；关掉弹层不清，草稿留在内存里等下次接着写。 */
function reset(): void {
  content.value = ''
  noteId.value = null
  savedContent.value = ''
  error.value = null
  status.value = null
}

/**
 * 关闭弹层。
 *
 * **不清空正文**：早先关闭时会 reset，于是「再按一次 Ctrl+K」或「按 Esc 没保存上」
 * 都会把刚写的内容抹掉——这是最容易丢东西的一条路径。草稿留在组件状态里，
 * 下次唤起直接接着写；保存成功后由 `save()` 自己 reset。
 */
function close(): void {
  open.value = false
  restoreFocus?.focus()
  restoreFocus = null
}

/** 唤起前聚焦的元素，关闭时归还（键盘用户关掉弹层后不该掉到 <body>）。 */
let restoreFocus: HTMLElement | null = null

function openDialog(): void {
  error.value = null
  const active = document.activeElement
  restoreFocus = active instanceof HTMLElement ? active : null
  open.value = true
  // 唤起后自动聚焦：否则用户要先点一下输入框才能打字
  void nextTick(() => inputRef.value?.focus())
}

/** Tab 在弹层内循环——弹层是模态的，焦点不该跑到背后的后台上。 */
function trapTab(event: KeyboardEvent): void {
  const root = inputRef.value?.closest('.dialog')
  if (!root) return
  const items = Array.from(
    root.querySelectorAll<HTMLElement>('button:not([disabled]), textarea:not([disabled])'),
  )
  if (!items.length) return
  const first = items[0]
  const last = items[items.length - 1]
  if (event.shiftKey && document.activeElement === first) {
    event.preventDefault()
    last.focus()
  } else if (!event.shiftKey && document.activeElement === last) {
    event.preventDefault()
    first.focus()
  }
}

/**
 * 关闭前尽力保存一次（不阻塞关闭）。
 *
 * 保存失败也不拦着——内容还在 `content` 里，下次唤起能看见，
 * 比把人困在一个关不掉的弹层里合理。
 */
function finish(): void {
  void save(false)
  close()
}

/** 焦点在输入框 / 可编辑区时不要抢 Ctrl+K（编辑器里它有别的含义）。 */
function isEditable(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false
  const tag = target.tagName
  return (
    tag === 'INPUT' ||
    tag === 'TEXTAREA' ||
    tag === 'SELECT' ||
    target.isContentEditable
  )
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
    // 通知笔记页刷新列表：弹层保存后那一页还停在旧数据上（看不到刚记的内容）
    window.dispatchEvent(new CustomEvent('qingci:note-saved', { detail: { id: note.id } }))
    if (closeAfter) {
      reset()
      close()
    }
  } catch (err) {
    error.value = err instanceof Error ? err.message : '保存失败'
  } finally {
    saving.value = false
  }
}

function onKeydown(event: KeyboardEvent): void {
  const isK = event.key.toLowerCase() === 'k'
  if ((event.ctrlKey || event.metaKey) && isK) {
    if (open.value) {
      // 已经开着：保存并关闭，不要直接 close（那会把当前内容留在孤儿状态）
      event.preventDefault()
      finish()
      return
    }
    // 编辑区里不抢快捷键：在文章 / 笔记正文里按 Ctrl+K 有别的用途
    if (isEditable(event.target)) return
    event.preventDefault()
    openDialog()
    return
  }
  if (!open.value) return

  if (event.key === 'Tab') {
    trapTab(event)
    return
  }
  if (event.key === 'Escape') {
    event.preventDefault()
    finish()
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

/**
 * 供触屏设备唤起：手机上按不出 Ctrl+K，后台导航里放了一个「随手记」按钮，
 * 点击时派发这个事件。用自定义事件而不是共享 store，是因为弹层本身就是
 * 单例（挂在 ContentPage 里），再引一层状态反而绕。
 */
function onExternalOpen(): void {
  if (!open.value) openDialog()
}

onMounted(() => {
  window.addEventListener('keydown', onKeydown)
  window.addEventListener('qingci:quick-note', onExternalOpen)
})
onUnmounted(() => {
  window.removeEventListener('qingci:quick-note', onExternalOpen)
  window.removeEventListener('keydown', onKeydown)
  if (autosaveTimer !== undefined) window.clearInterval(autosaveTimer)
})
</script>

<template>
  <Teleport to="body">
    <div v-if="open" class="overlay" @click.self="finish">
      <div class="dialog" role="dialog" aria-modal="true" aria-label="快速笔记">
        <div class="dialog__head">
          <span class="dialog__title">快速笔记</span>
          <span class="dialog__hint">Ctrl/⌘ + Enter 保存 · Esc 关闭 · 每 30 秒自动保存</span>
        </div>

        <textarea
          ref="inputRef"
          v-model="content"
          class="dialog__input"
          rows="6"
          placeholder="记点什么… 支持 Markdown 与 #标签"
        />

        <p v-if="error" class="dialog__error">{{ error }}</p>
        <p v-else-if="status" class="dialog__status">{{ status }}</p>

        <div class="dialog__actions">
          <button class="button button--sm" type="button" :disabled="saving" @click="save(false)">
            {{ saving ? '保存中…' : '保存' }}
          </button>
          <button class="button button--sm button--primary" type="button" :disabled="saving" @click="save(true)">
            保存并关闭
          </button>
          <button class="button button--sm" type="button" @click="finish">关闭</button>
        </div>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.overlay {
  position: fixed;
  inset: 0;
  z-index: var(--z-modal, 60);
  display: flex;
  align-items: flex-start;
  justify-content: center;
  padding: 12vh var(--space-5) var(--space-8);
  background: var(--color-overlay);
  backdrop-filter: blur(4px);
}

.dialog {
  width: 100%;
  max-width: 36rem;
  padding: var(--space-5) var(--space-6);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  background: var(--color-surface-modal);
  box-shadow: var(--shadow-modal);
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
  border-radius: var(--radius-sm);
  background: var(--color-input);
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
  color: var(--color-danger);
}

.dialog__status {
  margin: 0.6rem 0 0;
  font-size: 0.75rem;
  color: var(--color-ok);
}

.dialog__actions {
  display: flex;
  justify-content: flex-end;
  gap: 0.6rem;
  margin-top: 0.9rem;
}

</style>
