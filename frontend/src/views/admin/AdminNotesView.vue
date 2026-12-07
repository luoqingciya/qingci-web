<script setup lang="ts">
/**
 * 快速笔记（规划书 10.2）：Markdown、``#标签`` 自动归类、每 30 秒自动保存。
 *
 * 这里负责浏览与编辑已有笔记；随手记录走全局 ``Ctrl/⌘ + K`` 弹层
 * （``components/QuickNoteDialog.vue``）。
 */
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { onBeforeRouteLeave, useRoute, useRouter } from 'vue-router'

import { createNote, deleteNote, fetchNotes, updateNote } from '../../api/workspace'
import type { Note } from '../../api/types'
import AdminNav from '../../components/AdminNav.vue'
import Pagination from '../../components/Pagination.vue'
import AiTextAssist from '../../components/AiTextAssist.vue'
import ContentPage from '../../components/ContentPage.vue'
import PageState from '../../components/PageState.vue'
import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
import { useToast } from '../../composables/useToast'
import { formatDateTime } from '../../utils/format'
import { areaPath } from '../../utils/nav'

const AUTOSAVE_INTERVAL_MS = 30_000
const PAGE_SIZE = 20

const route = useRoute()
const router = useRouter()

const dialog = useDialog()

const notes = ref<Note[]>([])
const total = ref(0)
const loading = ref(true)
const saving = ref(false)
const error = ref<string | null>(null)
const toast = useToast()
// 自动保存的提示保留内联：它出现得很频繁，用浮层会一直弹
const status = ref<string | null>(null)

const editingId = ref<number | null>(null)
const draft = ref('')
const savedDraft = ref('')

/** 阅读态：点击笔记在原生居中弹窗中查看 Markdown 渲染结果，无需进入编辑框。 */
const readingId = ref<number | null>(null)
const readingHtml = ref('')
const readerDialogRef = ref<HTMLDialogElement | null>(null)

/** 预览态：编辑中切到渲染结果。 */
const previewing = ref(false)
/**
 * 渲染结果。`useMarkdown` 里有 markdown-it + DOMPurify（打包后约 253KB），
 * **按需动态导入**——按需加载不拖慢首屏。
 * 渲染结果已过 `html:false` + DOMPurify 双层消毒，故 v-html 安全。
 */
const previewHtml = ref('')

/**
 * 连续序号（1..total）：后端列表按更新时间倒序，最新一条编号为 total，
 * 删除后自动收紧，不再暴露数据库自增主键导致编号无限顺延。
 */
function noteNumberByIndex(index: number): number {
  const num = total.value - ((page.value - 1) * PAGE_SIZE + index)
  return num > 0 ? num : index + 1
}

function noteNumberById(id: number | null): number | null {
  if (id === null) return null
  const idx = notes.value.findIndex((n) => n.id === id)
  return idx === -1 ? null : noteNumberByIndex(idx)
}

const readingNote = computed(() =>
  readingId.value === null ? null : (notes.value.find((n) => n.id === readingId.value) ?? null),
)
const readingNumber = computed(() => noteNumberById(readingId.value))
const editingNumber = computed(() => noteNumberById(editingId.value))

async function renderMd(text: string): Promise<string> {
  const { renderMarkdown } = await import('../../composables/useMarkdown')
  return renderMarkdown(text)
}

async function togglePreview(): Promise<void> {
  if (previewing.value) {
    previewing.value = false
    return
  }
  previewHtml.value = await renderMd(draft.value)
  previewing.value = true
}

async function openReader(note: Note): Promise<void> {
  if (dirty.value) {
    await save()
  }
  closeEditor()
  readingId.value = note.id
  readingHtml.value = await renderMd(note.content)
  await nextTick()
  const el = readerDialogRef.value
  if (el && !el.open) {
    el.showModal()
  }
}

function closeReader(): void {
  const el = readerDialogRef.value
  if (el?.open) {
    el.close()
  }
  readingId.value = null
  readingHtml.value = ''
}

function onReaderDialogClose(): void {
  readingId.value = null
  readingHtml.value = ''
}

function onReaderBackdropClick(event: MouseEvent): void {
  if (event.target === readerDialogRef.value) {
    closeReader()
  }
}

function filterByTagFromReader(tag: string): void {
  closeReader()
  filterByTag(tag)
}

async function removeFromReader(note: Note): Promise<void> {
  // 先关闭原生 top-layer 弹窗，避免遮挡全局确认弹窗
  closeReader()
  await remove(note)
}

async function copyNoteContent(content: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(content)
    toast.success('已复制 Markdown 内容')
  } catch {
    toast.error('复制失败，请手动选中复制')
  }
}

const page = computed(() => Number(route.query.page ?? 1) || 1)
const totalPages = computed(() => Math.max(1, Math.ceil(total.value / PAGE_SIZE)))
const dirty = computed(() => editingId.value !== null && draft.value !== savedDraft.value)

/** 当前标签筛选。放在 URL 里，可分享、可后退。 */
const activeTag = computed(() => {
  const raw = route.query.tag
  return typeof raw === 'string' ? raw : ''
})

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
    toast.success('已插入摘要')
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
  toast.success('已应用改写')
}

let autosaveTimer: number | undefined

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    const data = await fetchNotes({
      page: page.value,
      page_size: PAGE_SIZE,
      tag: activeTag.value || undefined,
    })
    notes.value = data.items
    total.value = data.total
  } catch (err) {
    error.value = err instanceof Error ? err.message : '加载失败'
  } finally {
    loading.value = false
  }
}

/**
 * 点标签筛选。
 *
 * **同时清掉 page**：否则在第 3 页点一个只有 1 页的标签会看到空白。
 * 再点同一个标签则取消筛选（标签既能进也能出）。
 */
function filterByTag(tag: string): void {
  const next = tag === activeTag.value ? '' : tag
  void router.push({
    path: areaPath('admin', '/notes'),
    query: next ? { tag: next } : {},
  })
}

function openNote(note: Note): void {
  closeReader()
  editingId.value = note.id
  draft.value = note.content
  savedDraft.value = note.content
  status.value = null
  previewing.value = false
}

function closeEditor(): void {
  editingId.value = null
  draft.value = ''
  savedDraft.value = ''
  selectedText.value = ''
  previewing.value = false
}

async function saveAndRead(): Promise<void> {
  const id = editingId.value
  if (id === null) return
  if (dirty.value) {
    await save()
    if (dirty.value) return
  }
  const target = notes.value.find((n) => n.id === id)
  closeEditor()
  if (target) {
    await openReader(target)
  }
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
  if (!(await dialog.confirm({ title: '删除这条笔记？', tone: 'danger', confirmText: '删除' }))) return
  // 删之前留一份正文：笔记没有回收站，撤销只能靠「用同样内容再建一条」
  const content = note.content
  try {
    await deleteNote(note.id)
    if (editingId.value === note.id) closeEditor()
    if (readingId.value === note.id) closeReader()
    await load()
    toast.success('已删除笔记', {
      action: { label: '撤销', handler: () => void restoreNote(content) },
      // 撤销窗口比普通提示长：用户要反应过来「删错了」再点
      duration: 8000,
    })
  } catch (err) {
    error.value = err instanceof Error ? err.message : '删除失败'
  }
}

/** 撤销删除：按原正文重建一条（id 会变，标签由正文重新推导）。 */
async function restoreNote(content: string): Promise<void> {
  try {
    await createNote({ content })
    await load()
    toast.success('笔记已恢复')
  } catch (err) {
    error.value = err instanceof Error ? err.message : '恢复失败'
  }
}

/**
 * 弹层（Ctrl+K）保存成功后会广播 `qingci:note-saved`。
 *
 * 不刷新的话，用户在别的页面随手记一条，回到笔记页却看不到——只能手动刷新，
 * 很容易以为「没记上」再记一遍。
 */
function onQuickNoteSaved(): void {
  void load()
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
  window.addEventListener('qingci:note-saved', onQuickNoteSaved)
})

onUnmounted(() => {
  if (autosaveTimer !== undefined) window.clearInterval(autosaveTimer)
  window.removeEventListener('beforeunload', beforeUnload)
  window.removeEventListener('qingci:note-saved', onQuickNoteSaved)
})

/**
 * 切换菜单前先把未保存的草稿落盘。
 *
 * 自动保存是 30 秒一次，切页面时最多会丢掉 29 秒的打字内容——而这一页
 * 完全没有「保存」按钮，用户根本没机会手动保住。先静默保存再放行；
 * 保存失败才问，避免「以为存了其实没存」。
 */
onBeforeRouteLeave(async () => {
  if (!dirty.value) return true
  await save()
  if (!dirty.value) return true
  return dialog.confirm({
    title: '草稿没能保存',
    message: '仍然离开的话，这次的修改会丢失。',
    tone: 'danger',
    confirmText: '仍然离开',
    cancelText: '留在此页',
  })
})

watch(() => [route.query.page, route.query.tag], load)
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

    <!-- 阅读弹窗：原生居中 <dialog>，支持 ESC 与点击遮罩关闭 -->
    <dialog
      ref="readerDialogRef"
      class="reader-modal"
      closedby="any"
      aria-label="阅读笔记"
      @close="onReaderDialogClose"
      @click="onReaderBackdropClick"
    >
      <div v-if="readingNote !== null" class="reader-modal__panel">
        <header class="reader-modal__head">
          <div class="reader__meta">
            <span class="reader__badge">笔记 #{{ readingNumber }}</span>
            <span class="reader__time">更新于 {{ formatDateTime(readingNote.updated_at) }}</span>
          </div>
          <div class="reader__actions">
            <button class="link" type="button" @click="copyNoteContent(readingNote.content)">
              复制
            </button>
            <button class="link" type="button" @click="openNote(readingNote)">编辑</button>
            <button
              class="link link--danger"
              type="button"
              @click="removeFromReader(readingNote)"
            >
              删除
            </button>
            <button class="link" type="button" @click="closeReader">关闭</button>
          </div>
        </header>

        <div v-if="readingNote.tags.length" class="reader-modal__tags">
          <button
            v-for="tag in readingNote.tags"
            :key="tag"
            class="tag"
            :class="{ 'is-active': tag === activeTag }"
            type="button"
            @click="filterByTagFromReader(tag)"
          >
            #{{ tag }}
          </button>
        </div>

        <!-- 渲染结果已过 markdown-it(html:false) + DOMPurify，v-html 安全 -->
        <div class="markdown reader-modal__body" v-html="readingHtml" />
      </div>
    </dialog>

    <!-- 编辑器 -->
    <section v-if="editingId !== null" class="editor">
      <div class="editor__head">
        <span class="editor__label">
          {{ editingNumber !== null ? `编辑中 · 笔记 #${editingNumber}` : '编辑中' }}
        </span>
        <span v-if="dirty" class="editor__dirty">未保存</span>
        <button class="link" type="button" @click="togglePreview">
          {{ previewing ? '继续编辑' : '预览' }}
        </button>
        <button class="link" type="button" :disabled="saving" @click="save">
          {{ saving ? '保存中…' : '立即保存' }}
        </button>
        <button class="link" type="button" :disabled="saving" @click="saveAndRead">
          完成阅读
        </button>
        <button class="link" type="button" @click="closeEditor">关闭</button>
      </div>
      <textarea
        v-if="!previewing"
        ref="draftEl"
        v-model="draft"
        class="editor__input"
        rows="10"
        @select="syncSelection"
        @keyup="syncSelection"
        @mouseup="syncSelection"
      />
      <!-- 预览态：渲染结果已过 markdown-it(html:false) + DOMPurify，v-html 安全 -->
      <div v-else class="markdown editor__preview" v-html="previewHtml" />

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

    <p v-if="activeTag" class="filter">
      <span>正在看标签 <strong>#{{ activeTag }}</strong></span>
      <button class="link" type="button" @click="filterByTag(activeTag)">清除筛选</button>
    </p>

    <PageState v-if="loading" kind="loading" title="正在加载笔记" />
    <PageState
      v-else-if="!notes.length"
      kind="empty"
      :title="activeTag ? `没有带 #${activeTag} 标签的笔记` : '还没有笔记'"
      description="按 Ctrl/⌘ + K 可以随时记一条，或点右上角新建笔记。"
    />

    <ul v-else class="list">
      <li
        v-for="(note, index) in notes"
        :key="note.id"
        class="item"
        :class="{ 'is-active': readingId === note.id || editingId === note.id }"
      >
        <div class="item__main">
          <button class="item__open" type="button" @click="openReader(note)">
            <span class="item__seq">#{{ noteNumberByIndex(index) }}</span>
            <span class="item__text">{{ note.content.split('\n')[0] }}</span>
          </button>
          <p class="item__meta">
            <!-- 标签是**入口**而不是装饰：点了就按它筛选，再点一次取消 -->
            <button
              v-for="tag in note.tags"
              :key="tag"
              class="tag"
              :class="{ 'is-active': tag === activeTag }"
              type="button"
              @click="filterByTag(tag)"
            >
              #{{ tag }}
            </button>
            <span>{{ formatDateTime(note.updated_at) }}</span>
          </p>
        </div>
        <div class="item__actions">
          <button class="link" type="button" @click="openReader(note)">查看</button>
          <button class="link" type="button" @click="openNote(note)">编辑</button>
          <button class="link link--danger" type="button" @click="remove(note)">删除</button>
        </div>
      </li>
    </ul>

    <Pagination
      :page="page"
      :total-pages="totalPages"
      @change="router.push({ path: areaPath('admin', '/notes'), query: { ...route.query, page: $event } })"
    />
  </ContentPage>
</template>

<style scoped>
.head__actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.75rem;
}

.head__hint {
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}

/* 阅读弹窗：原生居中 <dialog>，不挤压下方列表 */
.reader-modal {
  width: min(46rem, calc(100vw - 2rem));
  max-height: 85dvh;
  margin: auto;
  padding: 0;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-xl);
  background: var(--color-canvas);
  color: var(--color-text);
  box-shadow: var(--shadow-modal);
  overflow: hidden;
}

.reader-modal::backdrop {
  background: rgba(0, 0, 0, 0.62);
  backdrop-filter: blur(6px);
  -webkit-backdrop-filter: blur(6px);
}

.reader-modal__panel {
  display: flex;
  flex-direction: column;
  max-height: 85dvh;
}

.reader-modal__head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  padding: 1rem 1.35rem 0.85rem;
  border-bottom: 1px solid var(--color-border-soft);
  background: var(--color-surface);
}

.reader__meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  font-size: var(--text-xs);
  color: var(--color-text-dim);
  font-variant-numeric: tabular-nums;
}

.reader__badge {
  padding: 0.12rem 0.5rem;
  border-radius: var(--radius-xs);
  background: var(--color-accent-soft);
  color: var(--color-accent);
  font-weight: 600;
}

.reader__actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.75rem;
  font-size: var(--text-xs);
}

.reader-modal__tags {
  display: flex;
  flex-wrap: wrap;
  gap: 0.45rem;
  padding: 0.75rem 1.35rem 0;
}

.reader-modal__body {
  flex: 1;
  min-height: 8rem;
  padding: 1rem 1.35rem 1.5rem;
  overflow-y: auto;
  overflow-x: auto;
  overscroll-behavior: contain;
}

/* 编辑器是「当前正在写的东西」，用承载面把它和下方列表分开。
   改版前只有一个透明边框，编辑框与列表项看起来属于同一层级。 */
.editor {
  margin-bottom: 1.5rem;
  padding: 1rem 1.1rem 1.1rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  background: var(--color-surface);
  box-shadow: var(--shadow-card);
}

.editor__head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.75rem;
  margin-bottom: 0.6rem;
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}

.editor__dirty {
  color: var(--color-warn);
}

.editor__input {
  width: 100%;
  padding: 0.75rem 0.85rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-input);
  color: var(--color-text);
  font-family: var(--font-mono);
  font-size: var(--text-base);
  line-height: 1.75;
  resize: vertical;
}

.editor__input:focus {
  outline: none;
  border-color: var(--color-accent-border);
}

/* 预览态：与编辑框同宽同内边距的容器，正文排版交给全局 `.markdown` */
.editor__preview {
  min-height: 12rem;
  padding: 0.75rem 0.85rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-input);
  overflow-x: auto;
}

.editor__hint {
  margin: 0.6rem 0 0;
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}

/* 当前标签筛选：显示正在看什么，并给一个清除入口 */
.filter {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.75rem;
  margin: 0 0 0.75rem;
  font-size: var(--text-sm);
  color: var(--color-text-muted);
}

.filter strong {
  font-weight: 500;
  color: var(--color-accent);
}

/* 笔记是清单，不是卡片：靠分隔线与 hover 定位当前行 */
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
  padding: 0.8rem 0.6rem;
  border-bottom: 1px solid var(--color-border-soft);
  border-radius: var(--radius-sm);
  transition: background 0.16s ease;
}

.item:hover {
  background: var(--color-hover);
}

.item.is-active {
  background: var(--color-accent-soft);
}

.item:last-child {
  border-bottom: none;
}

.item__main {
  flex: 1;
  min-width: 0;
}

.item__open {
  display: flex;
  align-items: baseline;
  gap: 0.55rem;
  width: 100%;
  padding: 0;
  border: 0;
  background: transparent;
  color: inherit;
  text-align: left;
  cursor: pointer;
}

.item__open:hover .item__text {
  color: var(--color-accent);
}

.item__seq {
  flex-shrink: 0;
  font-family: var(--font-mono);
  font-size: var(--text-xs);
  color: var(--color-text-dim);
  font-variant-numeric: tabular-nums;
}

/* 两行截断而不是一行：笔记的首行常常只是标题或半句话，
   单行省略会把大部分内容藏掉，读者必须点进去才知道写了什么。 */
.item__text {
  display: -webkit-box;
  margin: 0;
  overflow: hidden;
  font-size: var(--text-base);
  line-height: 1.6;
  transition: color 0.16s var(--ease-out);
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
}

.item__meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.5rem;
  margin: 0.4rem 0 0;
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}

/* 标签现在是按钮（点了按它筛选）。底色与字体都交给全局的 `.tag`——
   那里窄屏会放大触控目标、也提供了底色；在这里再写一份会因 scoped 特异性更高而盖掉。 */
.tag {
  font: inherit;
  cursor: pointer;
  transition:
    color 0.16s ease,
    border-color 0.16s ease,
    background 0.16s ease;
}

.tag:hover {
  color: var(--color-text);
  background: var(--color-surface-soft);
}

.tag.is-active {
  border-color: var(--color-accent-border);
  background: var(--color-accent-soft);
  color: var(--color-accent);
}

.item__actions {
  display: flex;
  align-items: center;
  gap: 0.15rem;
  white-space: nowrap;
}

@media (max-width: 48rem) {
  .item {
    flex-wrap: wrap;
  }

  .item__actions {
    width: 100%;
    justify-content: flex-end;
  }
}

</style>
