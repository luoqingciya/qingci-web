<script setup lang="ts">
/**
 * 快速笔记（规划书 10.2）：Markdown、``#标签`` 自动归类、每 30 秒自动保存。
 *
 * 这里负责浏览与编辑已有笔记；随手记录走全局 ``Ctrl/⌘ + K`` 弹层
 * （``components/QuickNoteDialog.vue``）。
 */
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'

import { createNote, deleteNote, fetchNotes, updateNote } from '../../api/workspace'
import type { Note } from '../../api/types'
import AdminNav from '../../components/AdminNav.vue'
import AiTextAssist from '../../components/AiTextAssist.vue'
import ContentPage from '../../components/ContentPage.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { formatDateTime } from '../../utils/format'
import { areaPath } from '../../utils/nav'

const AUTOSAVE_INTERVAL_MS = 30_000
const PAGE_SIZE = 20

const route = useRoute()
const router = useRouter()

const notes = ref<Note[]>([])
const total = ref(0)
const loading = ref(true)
const saving = ref(false)
const error = ref<string | null>(null)
const status = ref<string | null>(null)

const editingId = ref<number | null>(null)
const draft = ref('')
const savedDraft = ref('')

const page = computed(() => Number(route.query.page ?? 1) || 1)
const totalPages = computed(() => Math.max(1, Math.ceil(total.value / PAGE_SIZE)))
const dirty = computed(() => editingId.value !== null && draft.value !== savedDraft.value)

const draftEl = ref<HTMLTextAreaElement | null>(null)
const selectedText = ref('')

/**
 * AI 处理哪段文本：**有选中就处理选中**，否则处理全文。
 * 只有编辑器知道有没有选区，所以这个判断留在视图层。
 */
const aiSource = computed(() => selectedText.value || draft.value)
const aiApplyLabels = computed(() => ({
  summary: '插入到开头',
  rewrite: selectedText.value ? '替换选中' : '替换全文',
}))

function syncSelection(): void {
  const el = draftEl.value
  if (!el) {
    selectedText.value = ''
    return
  }
  selectedText.value =
    el.selectionStart !== el.selectionEnd ? el.value.slice(el.selectionStart, el.selectionEnd) : ''
}

/** 摘要插到开头（笔记的摘要读起来就该在最上面），改写则替换选中或全文。 */
function applyAI(payload: { text: string; mode: 'summary' | 'rewrite' }): void {
  if (payload.mode === 'summary') {
    draft.value = [`> ${payload.text}`, draft.value].join('\n\n').trim()
    status.value = '已插入摘要'
    return
  }
  const el = draftEl.value
  if (selectedText.value && el) {
    const { selectionStart, selectionEnd, value } = el
    draft.value = value.slice(0, selectionStart) + payload.text + value.slice(selectionEnd)
  } else {
    draft.value = payload.text
  }
  selectedText.value = ''
  status.value = '已应用改写'
}

let autosaveTimer: number | undefined

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    const data = await fetchNotes({ page: page.value, page_size: PAGE_SIZE })
    notes.value = data.items
    total.value = data.total
  } catch (err) {
    error.value = err instanceof Error ? err.message : '加载失败'
  } finally {
    loading.value = false
  }
}

function openNote(note: Note): void {
  editingId.value = note.id
  draft.value = note.content
  savedDraft.value = note.content
  status.value = null
}

function closeEditor(): void {
  editingId.value = null
  draft.value = ''
  savedDraft.value = ''
  selectedText.value = ''
}

async function save(): Promise<void> {
  if (editingId.value === null || !dirty.value) return
  const text = draft.value.trim()
  if (!text) return

  saving.value = true
  error.value = null
  try {
    await updateNote(editingId.value, { content: text })
    savedDraft.value = draft.value
    status.value = `已自动保存 ${new Date().toLocaleTimeString()}`
    await load()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '保存失败'
  } finally {
    saving.value = false
  }
}

async function createBlank(): Promise<void> {
  error.value = null
  try {
    const note = await createNote({ content: '新笔记' })
    await load()
    openNote(note)
  } catch (err) {
    error.value = err instanceof Error ? err.message : '新建失败'
  }
}

async function remove(note: Note): Promise<void> {
  if (!window.confirm('删除这条笔记？')) return
  try {
    await deleteNote(note.id)
    if (editingId.value === note.id) closeEditor()
    await load()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '删除失败'
  }
}

function beforeUnload(event: BeforeUnloadEvent): void {
  if (!dirty.value) return
  event.preventDefault()
  event.returnValue = ''
}

onMounted(async () => {
  setPageMeta({ title: '笔记' })
  await load()
  autosaveTimer = window.setInterval(() => {
    void save()
  }, AUTOSAVE_INTERVAL_MS)
  window.addEventListener('beforeunload', beforeUnload)
})

onUnmounted(() => {
  if (autosaveTimer !== undefined) window.clearInterval(autosaveTimer)
  window.removeEventListener('beforeunload', beforeUnload)
})

watch(() => route.query.page, load)
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <div class="head">
      <h1 class="title">笔记</h1>
      <div class="head__actions">
        <span class="head__hint">Ctrl/⌘ + K 随手记</span>
        <button class="button button--primary" type="button" @click="createBlank">
          新建笔记
        </button>
      </div>
    </div>

    <p v-if="error" class="hint hint--error">{{ error }}</p>
    <p v-else-if="status" class="hint hint--ok">{{ status }}</p>

    <!-- 编辑器 -->
    <section v-if="editingId !== null" class="editor">
      <div class="editor__head">
        <span class="editor__label">编辑中 #{{ editingId }}</span>
        <span v-if="dirty" class="editor__dirty">未保存</span>
        <button class="link" type="button" :disabled="saving" @click="save">
          {{ saving ? '保存中…' : '立即保存' }}
        </button>
        <button class="link" type="button" @click="closeEditor">关闭</button>
      </div>
      <textarea
        ref="draftEl"
        v-model="draft"
        class="editor__input"
        rows="10"
        @select="syncSelection"
        @keyup="syncSelection"
        @mouseup="syncSelection"
      />

      <AiTextAssist
        :text="aiSource"
        empty-hint="先写点内容"
        :apply-labels="aiApplyLabels"
        @apply="applyAI"
      />

      <p class="editor__hint">
        支持 Markdown 与 <code>#标签</code>，标签由正文自动提取；每 30 秒自动保存。
      </p>
    </section>

    <p v-if="loading" class="hint">加载中…</p>
    <p v-else-if="!notes.length" class="hint">还没有笔记，按 Ctrl/⌘ + K 记一条。</p>

    <ul v-else class="list">
      <li v-for="note in notes" :key="note.id" class="item">
        <div class="item__main">
          <p class="item__text">{{ note.content.split('\n')[0] }}</p>
          <p class="item__meta">
            <span v-for="tag in note.tags" :key="tag" class="tag">#{{ tag }}</span>
            <span>{{ formatDateTime(note.updated_at) }}</span>
          </p>
        </div>
        <div class="item__actions">
          <button class="link" type="button" @click="openNote(note)">编辑</button>
          <button class="link link--danger" type="button" @click="remove(note)">删除</button>
        </div>
      </li>
    </ul>

    <nav v-if="totalPages > 1" class="pager">
      <button
        class="pager__button"
        type="button"
        :disabled="page <= 1"
        @click="router.push({ path: areaPath('admin', '/notes'), query: { page: page - 1 } })"
      >
        上一页
      </button>
      <span class="pager__info">{{ page }} / {{ totalPages }}</span>
      <button
        class="pager__button"
        type="button"
        :disabled="page >= totalPages"
        @click="router.push({ path: areaPath('admin', '/notes'), query: { page: page + 1 } })"
      >
        下一页
      </button>
    </nav>
  </ContentPage>
</template>

<style scoped>
.head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 1rem;
  margin-bottom: 1.25rem;
}

.title {
  margin: 0;
  font-size: 1.5rem;
  font-weight: 600;
}

.head__actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.75rem;
}

.head__hint {
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.editor {
  margin-bottom: 1.5rem;
  padding: 0.9rem;
  border: 1px solid var(--color-border);
  border-radius: 0.5rem;
}

.editor__head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.75rem;
  margin-bottom: 0.6rem;
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.editor__dirty {
  color: #e0af68;
}

.editor__input {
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

.editor__input:focus {
  outline: none;
  border-color: var(--color-accent);
}

.editor__hint {
  margin: 0.5rem 0 0;
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.hint {
  color: var(--color-text-muted);
}

.hint--error {
  color: #f7768e;
}

.hint--ok {
  color: #9ece6a;
}

.list {
  margin: 0;
  padding: 0;
  list-style: none;
}

.item {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 1rem;
  padding: 0.8rem 0;
  border-bottom: 1px solid rgba(255, 255, 255, 0.06);
}

.item__main {
  flex: 1;
  min-width: 0;
}

.item__text {
  margin: 0;
  font-size: 0.9375rem;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.item__meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.5rem;
  margin: 0.3rem 0 0;
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.tag {
  padding: 0.05rem 0.4rem;
  border: 1px solid var(--color-border);
  border-radius: 999px;
}

.item__actions {
  display: flex;
  gap: 0.7rem;
  white-space: nowrap;
}

.button {
  padding: 0.4rem 0.95rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: transparent;
  font-size: 0.8125rem;
  cursor: pointer;
}

.button--primary {
  border-color: var(--color-accent);
  color: var(--color-accent);
}

.link {
  padding: 0;
  border: none;
  background: none;
  font-size: 0.8125rem;
  color: var(--color-accent);
  cursor: pointer;
}

.link:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

.link--danger {
  color: #f7768e;
}

.pager {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 1rem;
  margin-top: 1.5rem;
}

.pager__button {
  padding: 0.3rem 0.85rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: transparent;
  font-size: 0.8125rem;
  cursor: pointer;
}

.pager__button:disabled {
  opacity: 0.4;
  cursor: not-allowed;
}

.pager__info {
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}
</style>
