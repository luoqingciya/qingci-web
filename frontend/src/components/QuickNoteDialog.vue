<script setup lang="ts">
/**
 * 快速笔记弹层（规划书 10.2）。
 *
 * 挂载在 `App.vue` 中作为后台全局单例：跨菜单切换不丢草稿。
 * 全局快捷键 ``Ctrl/Cmd + K`` 唤起；正文支持 Markdown 与 ``#标签``；
 * 打开期间每 30 秒自动保存一次，``Ctrl/Cmd + Enter`` 保存并关闭，``Ctrl/Cmd + S`` 仅保存。
 *
 * 防覆盖约定：凡是已保存到服务端且关闭弹层（包括 Esc / Ctrl+K / 点遮罩 / 点关闭 / 保存并关闭）
 * 都必须清空 `noteId`，确保下一次随手记默认新建一条而不是覆盖上一条；
 * 只有保存失败时保留正文与 `noteId`，方便下次唤起继续恢复或重试。
 */
import { nextTick, onMounted, onUnmounted, ref, watch } from 'vue'

import { useAuthStore } from '../stores/auth'
import { createNote, updateNote } from '../api/workspace'
import { useToast } from '../composables/useToast'

const AUTOSAVE_INTERVAL_MS = 30_000

const toast = useToast()

const open = ref(false)
const content = ref('')
const noteId = ref<number | null>(null)
const savedContent = ref('')
const saving = ref(false)
const error = ref<string | null>(null)
const status = ref<string | null>(null)
const auth = useAuthStore()
const draftKey = () => 'quick-note:' + auth.user?.id

watch([content, savedContent], () => {
  if (!auth.user) return
  try {
    if (content.value.trim() && content.value.trim() !== savedContent.value) {
      sessionStorage.setItem(draftKey(), content.value)
    } else sessionStorage.removeItem(draftKey())
  } catch { /* 存储受限时继续使用内存草稿 */ }
})

let autosaveTimer: number | undefined
let activeSavePromise: Promise<boolean> | null = null
let prevBodyOverflow: string | null = null
const inputRef = ref<HTMLTextAreaElement | null>(null)

/** 清空当前随手记状态，开启一条全新的草稿。 */
function reset(): void {
  content.value = ''
  noteId.value = null
  savedContent.value = ''
  error.value = null
  status.value = null
}

/** 仅关闭弹层并归还焦点。 */
function close(): void {
  open.value = false
  restoreFocus?.focus()
  restoreFocus = null
}

/** 唤起前聚焦的元素，关闭时归还（键盘用户关掉弹层后不该掉到 <body>）。 */
let restoreFocus: HTMLElement | null = null

function openDialog(): void {
  if (!content.value && auth.user) {
    try {
      const recovered = sessionStorage.getItem(draftKey())
      if (recovered) {
        content.value = recovered
        status.value = '已恢复上次未保存内容，将保存为新笔记'
      }
    } catch { /* 存储不可用 */ }
  }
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

async function performSave(): Promise<boolean> {
  const snapshot = content.value
  const text = snapshot.trim()
  if (!text) return true
  if (text === savedContent.value) return true

  saving.value = true
  error.value = null
  try {
    const note = noteId.value
      ? await updateNote(noteId.value, { content: text })
      : await createNote({ content: text })
    noteId.value = note.id
    savedContent.value = text
    status.value = `已保存 ${new Date().toLocaleTimeString()}`
    window.dispatchEvent(new CustomEvent('qingci:note-saved', { detail: { id: note.id } }))
    return true
  } catch (err) {
    error.value = err instanceof Error ? err.message : '保存失败'
    return false
  } finally {
    saving.value = false
  }
}

async function save(closeAfter = false): Promise<boolean> {
  if (activeSavePromise) {
    await activeSavePromise
  }

  const text = content.value.trim()
  if (!text || text === savedContent.value) {
    if (closeAfter) {
      reset()
      close()
    }
    return true
  }

  const run = performSave()
  activeSavePromise = run
  let ok = false
  try {
    ok = await run
  } finally {
    if (activeSavePromise === run) activeSavePromise = null
  }

  if (closeAfter && ok) {
    // 只有弹层尚未被重新编辑导致又有新改动时才清空
    if (content.value.trim() === savedContent.value) {
      reset()
      close()
    }
  }
  return ok
}

/**
 * Esc / 再次 Ctrl+K / 点击遮罩 / 点「关闭」统一走这里：
 * - 若无未保存改动且之前保存过（noteId !== null），清空 noteId，防止下次打开覆盖旧笔记；
 * - 若有未保存改动，先关闭弹层不阻塞用户，并在后台尽力保存；
 *   保存成功则清空状态，保存失败则保留正文与 noteId 并用 toast 告知。
 */
function finish(): void {
  const hasUnsaved = Boolean(content.value.trim()) && content.value.trim() !== savedContent.value
  close()
  if (!hasUnsaved) {
    if (noteId.value !== null) reset()
    return
  }
  void save(false).then((ok) => {
    if (open.value) return
    if (ok) {
      if (content.value.trim() === savedContent.value) {
        reset()
      }
    } else {
      toast.error('快速笔记保存失败，按 Ctrl/⌘ + K 可继续恢复')
    }
  })
}

function onKeydown(event: KeyboardEvent): void {
  // 忽略输入法合成态（如中文输入法候选框按 Esc 取消选词）
  if (event.isComposing || event.keyCode === 229) return

  const lowerKey = event.key.toLowerCase()
  if ((event.ctrlKey || event.metaKey) && lowerKey === 'k') {
    if (open.value) {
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

  if ((event.ctrlKey || event.metaKey) && lowerKey === 's') {
    event.preventDefault()
    void save(false)
    return
  }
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

function restoreBodyScroll(): void {
  if (prevBodyOverflow !== null) {
    document.body.style.overflow = prevBodyOverflow
    prevBodyOverflow = null
  }
}

watch(open, (value) => {
  if (autosaveTimer !== undefined) {
    window.clearInterval(autosaveTimer)
    autosaveTimer = undefined
  }
  if (value) {
    prevBodyOverflow = document.body.style.overflow
    document.body.style.overflow = 'hidden'
    autosaveTimer = window.setInterval(() => {
      if (content.value.trim()) void save(false)
    }, AUTOSAVE_INTERVAL_MS)
  } else {
    restoreBodyScroll()
  }
})

/**
 * 供触屏设备唤起：手机上按不出 Ctrl+K，后台导航里放了一个「随手记」按钮，
 * 点击时派发这个事件。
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
  restoreBodyScroll()
})
</script>

<template>
  <Teleport to="body">
    <div v-if="open" class="overlay" @click.self="finish">
      <div class="dialog" role="dialog" aria-modal="true" aria-label="快速笔记">
        <div class="dialog__head">
          <span class="dialog__title">快速笔记</span>
          <span class="dialog__hint">Ctrl/⌘ + Enter 保存并关闭 · Ctrl/⌘ + S 保存 · Esc 保存并关闭</span>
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
          <button
            v-if="content.trim() || noteId !== null"
            class="button button--sm dialog__clear"
            type="button"
            :disabled="saving"
            @click="reset"
          >
            清空新建
          </button>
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
  overflow-y: auto;
  overscroll-behavior: contain;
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
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: 0.6rem;
  margin-top: 0.9rem;
}

.dialog__clear {
  margin-right: auto;
}
</style>
