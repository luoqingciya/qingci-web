<script setup lang="ts">
import SaveStatus from '../../components/SaveStatus.vue'
import MarkdownTools from '../../components/MarkdownTools.vue'
const tools = ref<InstanceType<typeof MarkdownTools> | null>(null)
const previewEl = ref<HTMLElement | null>(null)
/**
 * 快速笔记（规划书 10.2）：左右双栏工作台（Markdown、#标签自动归类、防抖自动保存）。
 *
 * 随手记录走全局 Ctrl/⌘ + K 弹层（components/QuickNoteDialog.vue）；
 * 这里提供浏览、搜索、标签筛选、阅读与编辑一体化的后台笔记工作台。
 */
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { onBeforeRouteLeave, onBeforeRouteUpdate, useRoute, useRouter } from 'vue-router'

import { createNote, deleteNote, fetchNotes, updateNote } from '../../api/workspace'
import type { Note } from '../../api/types'
import AdminNav from '../../components/AdminNav.vue'
import AiTextAssist from '../../components/AiTextAssist.vue'
import ContentPage from '../../components/ContentPage.vue'
import PageState from '../../components/PageState.vue'
import Pagination from '../../components/Pagination.vue'
import { useDialog } from '../../composables/useDialog'
import { useAuthStore } from '../../stores/auth'
import { setPageMeta } from '../../composables/usePageMeta'
import { useToast } from '../../composables/useToast'
import { formatDateTime } from '../../utils/format'
import { areaPath } from '../../utils/nav'
import { countNoteChars, extractNotePreview, extractNoteTags } from '../../utils/note'

const AUTOSAVE_DEBOUNCE_MS = 2_000
const PREVIEW_DEBOUNCE_MS = 150
const SEARCH_DEBOUNCE_MS = 300
const PAGE_SIZE = 20

type ViewMode = 'edit' | 'split' | 'read'
type MobilePane = 'list' | 'detail'

const route = useRoute()
const router = useRouter()
const dialog = useDialog()
const toast = useToast()

// ---------------- 列表与查询状态 ----------------

const notes = ref<Note[]>([])
const total = ref(0)
const initialLoading = ref(true)
const refreshing = ref(false)
const listError = ref<string | null>(null)

const page = computed(() => Math.max(1, Number(route.query.page ?? 1) || 1))
const totalPages = computed(() => Math.max(1, Math.ceil(total.value / PAGE_SIZE)))

const activeTag = computed(() => {
  const raw = route.query.tag
  return typeof raw === 'string' ? raw.trim() : ''
})

const activeKeyword = computed(() => {
  const raw = route.query.keyword
  return typeof raw === 'string' ? raw.trim() : ''
})

const searchInput = ref(activeKeyword.value)
let searchTimer: number | undefined

const availableTags = computed(() => {
  const counts = new Map<string, number>()
  for (const note of notes.value) {
    for (const tag of note.tags) {
      counts.set(tag, (counts.get(tag) ?? 0) + 1)
    }
  }
  if (activeTag.value && !counts.has(activeTag.value)) {
    counts.set(activeTag.value, 0)
  }
  return Array.from(counts.entries())
    .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
    .map(([tag, count]) => ({ tag, count }))
})

const listItems = computed(() =>
  notes.value.map((note) => ({
    note,
    preview: extractNotePreview(note.content),
  })),
)

// ---------------- 工作区与编辑状态 ----------------

const activeId = ref<number | null>(null)
const isCreating = ref(false)
const draft = ref('')
const savedDraft = ref('')
const viewMode = ref<ViewMode>('read')
const mobilePane = ref<MobilePane>('list')

const saving = ref(false)
const saveError = ref<string | null>(null)
const lastSavedLabel = ref<string | null>(null)

const draftEl = ref<HTMLTextAreaElement | null>(null)
const selectedText = ref('')
const selectionStart = ref(0)
const renderedHtml = ref('')

let cachedRenderer: ((src: string | null | undefined) => string) | null = null
let autosaveTimer: number | undefined
let previewTimer: number | undefined
let activeSavePromise: Promise<boolean> | null = null
let listRequest = 0

const activeNote = computed(() =>
  activeId.value === null ? null : (notes.value.find((n) => n.id === activeId.value) ?? null),
)

const hasSelection = computed(() => isCreating.value || activeNote.value !== null)
const dirty = computed(() => hasSelection.value && draft.value !== savedDraft.value)

// 异常刷新后的内容以副本恢复，避免覆盖在其他标签页更新过的笔记。
const recoveryKey = 'notes:recovery:' + useAuthStore().user?.id
const recovery = ref('')
try { recovery.value = sessionStorage.getItem(recoveryKey) ?? '' } catch { /* 可继续在线编辑 */ }

function storeRecovery(value: string) {
  try {
    if (value) sessionStorage.setItem(recoveryKey, value)
    else sessionStorage.removeItem(recoveryKey)
  } catch { /* 存储不可用时仍有离开保护 */ }
}

watch([draft, savedDraft], () => {
  if (recovery.value) return
  storeRecovery(dirty.value && draft.value.trim() ? draft.value : '')
})

async function recoverCopy() {
  if (dirty.value || saving.value) return
  await startNewNote()
  if (!isCreating.value) return
  draft.value = recovery.value
  recovery.value = ''
}

async function dismissRecovery() {
  if (!await dialog.confirm({ title: '丢弃未保存的笔记副本？', tone: 'danger', confirmText: '丢弃' })) return
  recovery.value = ''
  storeRecovery(dirty.value ? draft.value : '')
}

const liveTags = computed(() => extractNoteTags(draft.value))
const liveChars = computed(() => countNoteChars(draft.value))
const draftPreviewTitle = computed(() => {
  if (!draft.value.trim()) return '空白草稿'
  return extractNotePreview(draft.value).title
})

const aiSource = computed(() => selectedText.value || draft.value)
const aiApplyLabels = computed(() => ({
  summary: '插入到开头',
  rewrite: selectedText.value ? '替换选中' : '替换全文',
}))

// ---------------- Markdown 按需渲染 ----------------

async function renderMd(text: string): Promise<string> {
  if (!cachedRenderer) {
    const mod = await import('../../composables/useMarkdown')
    cachedRenderer = mod.renderMarkdown
  }
  return cachedRenderer(text)
}

async function refreshPreview(): Promise<void> {
  if (!hasSelection.value) {
    renderedHtml.value = ''
    return
  }
  if (viewMode.value === 'edit') return
  const target = draft.value
  const html = await renderMd(target)
  if (draft.value === target) {
    renderedHtml.value = html
  }
}

function schedulePreview(): void {
  if (previewTimer !== undefined) window.clearTimeout(previewTimer)
  if (viewMode.value === 'edit') return
  previewTimer = window.setTimeout(() => {
    void refreshPreview()
  }, PREVIEW_DEBOUNCE_MS)
}

// ---------------- 路由与列表加载 ----------------

function isDesktopViewport(): boolean {
  return typeof window !== 'undefined' && window.innerWidth > 928
}

function buildQuery(overrides: { page?: number | null; tag?: string | null; keyword?: string | null }) {
  const nextPage = overrides.page !== undefined ? overrides.page : page.value
  const nextTag = overrides.tag !== undefined ? overrides.tag : activeTag.value
  const nextKeyword = overrides.keyword !== undefined ? overrides.keyword : activeKeyword.value

  const query: Record<string, string> = {}
  if (nextTag) query.tag = nextTag
  if (nextKeyword) query.keyword = nextKeyword
  if (nextPage && nextPage > 1) query.page = String(nextPage)
  return query
}

async function load(options: { silent?: boolean; autoSelect?: boolean } = {}): Promise<void> {
  const request = ++listRequest
  const { silent = false, autoSelect = false } = options
  if (silent) {
    refreshing.value = true
  } else if (notes.value.length === 0) {
    initialLoading.value = true
  } else {
    refreshing.value = true
  }
  listError.value = null

  try {
    const data = await fetchNotes({
      page: page.value,
      page_size: PAGE_SIZE,
      tag: activeTag.value || undefined,
      keyword: activeKeyword.value || undefined,
    })
    if (request !== listRequest) return
    notes.value = data.items
    total.value = data.total

    if (!isCreating.value) {
      const requested = data.items.find(n => n.id === Number(route.query.selected))
      if (autoSelect && requested && !dirty.value) {
        applyNoteToWorkspace(requested, { mode:'read', openMobile:true })
        return
      }
      if (activeId.value !== null) {
        const matched = data.items.find((n) => n.id === activeId.value)
        if (matched) {
          if (!dirty.value) {
            draft.value = matched.content
            savedDraft.value = matched.content
            void refreshPreview()
          }
        } else if (!dirty.value) {
          activeId.value = null
          draft.value = ''
          savedDraft.value = ''
        }
      }

      if (autoSelect && activeId.value === null && data.items.length > 0 && isDesktopViewport()) {
        applyNoteToWorkspace(data.items[0], { mode: 'read', openMobile: false })
      }
    }
  } catch (err) {
    if (request !== listRequest) return
    listError.value = err instanceof Error ? err.message : '加载笔记失败'
  } finally {
    if (request === listRequest) {
      initialLoading.value = false
      refreshing.value = false
    }
  }
}

function applyNoteToWorkspace(
  note: Note,
  options: { mode?: ViewMode; openMobile?: boolean } = {},
): void {
  clearAutosaveTimer()
  isCreating.value = false
  activeId.value = note.id
  draft.value = note.content
  savedDraft.value = note.content
  selectedText.value = ''
  saveError.value = null
  lastSavedLabel.value = null
  if (options.mode) viewMode.value = options.mode
  if (options.openMobile !== false) mobilePane.value = 'detail'
  void refreshPreview()
}

// ---------------- 自动保存与防丢流 ----------------

function clearAutosaveTimer(): void {
  if (autosaveTimer !== undefined) {
    window.clearTimeout(autosaveTimer)
    autosaveTimer = undefined
  }
}

function scheduleAutosave(): void {
  clearAutosaveTimer()
  if (!dirty.value || !draft.value.trim()) return
  autosaveTimer = window.setTimeout(() => {
    void save({ manual: false })
  }, AUTOSAVE_DEBOUNCE_MS)
}

function upsertLocalNote(saved: Note, isNewRecord: boolean): void {
  const matchesTag = !activeTag.value || saved.tags.includes(activeTag.value)
  const matchesKeyword =
    !activeKeyword.value ||
    saved.content.toLowerCase().includes(activeKeyword.value.toLowerCase())

  const idx = notes.value.findIndex((n) => n.id === saved.id)
  if (!matchesTag || !matchesKeyword) {
    if (idx !== -1) {
      notes.value.splice(idx, 1)
      total.value = Math.max(0, total.value - 1)
    }
    return
  }

  if (idx !== -1) {
    notes.value.splice(idx, 1)
    if (page.value === 1) {
      notes.value.unshift(saved)
    } else {
      notes.value.splice(idx, 0, saved)
    }
    return
  }

  if (isNewRecord) {
    total.value += 1
    if (page.value === 1) {
      notes.value.unshift(saved)
      if (notes.value.length > PAGE_SIZE) {
        notes.value.pop()
      }
    }
  }
}

async function performSave(options: { manual: boolean }): Promise<boolean> {
  if (!hasSelection.value || !dirty.value) return true

  const snapshot = draft.value
  const trimmed = snapshot.trim()

  if (!trimmed) {
    if (options.manual) {
      toast.error(isCreating.value ? '输入一点内容再保存吧' : '笔记内容不能为空')
    }
    return false
  }

  saving.value = true
  saveError.value = null
  const creatingNow = isCreating.value
  const targetId = activeId.value

  try {
    let saved: Note
    if (creatingNow || targetId === null) {
      saved = await createNote({ content: trimmed })
      isCreating.value = false
      activeId.value = saved.id
    } else {
      saved = await updateNote(targetId, { content: trimmed })
    }

    // 只标记 snapshot 为已保存，避免请求过程中用户继续输入被静默吞掉
    savedDraft.value = snapshot
    lastSavedLabel.value = new Date().toLocaleTimeString()
    upsertLocalNote(saved, creatingNow)

    if (options.manual) {
      toast.success(creatingNow ? '已创建笔记' : '已保存笔记')
    }
    return true
  } catch (err) {
    saveError.value = err instanceof Error ? err.message : '保存失败'
    if (options.manual) {
      toast.error(saveError.value)
    }
    return false
  } finally {
    saving.value = false
  }
}

async function save(options: { manual?: boolean } = {}): Promise<boolean> {
  clearAutosaveTimer()
  const manual = options.manual ?? false

  if (activeSavePromise) {
    const prevOk = await activeSavePromise
    if (!dirty.value) return prevOk
  }

  const run = performSave({ manual })
  activeSavePromise = run
  try {
    const ok = await run
    if (ok && dirty.value && draft.value.trim()) {
      scheduleAutosave()
    }
    return ok
  } finally {
    if (activeSavePromise === run) {
      activeSavePromise = null
    }
  }
}

async function ensureSavedBeforeLeave(): Promise<boolean> {
  clearAutosaveTimer()

  if (activeSavePromise) {
    await activeSavePromise
  }

  if (!dirty.value) return true

  if (!draft.value.trim()) {
    if (isCreating.value) {
      isCreating.value = false
      draft.value = ''
      savedDraft.value = ''
      return true
    }
    const discardEmpty = await dialog.confirm({
      title: '当前笔记内容为空',
      message: '清空后的内容无法保存。要放弃本次清空并恢复原内容吗？',
      tone: 'danger',
      confirmText: '恢复原内容并离开',
      cancelText: '继续编辑',
    })
    if (discardEmpty) {
      draft.value = savedDraft.value
      saveError.value = null
      return true
    }
    return false
  }

  const ok = await save({ manual: false })
  if (ok && !dirty.value) return true

  const discard = await dialog.confirm({
    title: '当前修改未能保存',
    message: '仍然切换或离开的话，未保存的内容将会丢失。',
    tone: 'danger',
    confirmText: '放弃修改并离开',
    cancelText: '留在此页',
  })
  if (discard && !recovery.value) storeRecovery('')
  return discard
}

// ---------------- 交互动作 ----------------

async function selectNote(note: Note): Promise<void> {
  if (!isCreating.value && activeId.value === note.id) {
    mobilePane.value = 'detail'
    return
  }
  if (!(await ensureSavedBeforeLeave())) return
  applyNoteToWorkspace(note, {
    mode: viewMode.value === 'split' ? 'split' : 'read',
    openMobile: true,
  })
}

async function startNewNote(): Promise<void> {
  if (isCreating.value && !draft.value.trim()) {
    mobilePane.value = 'detail'
    await nextTick()
    draftEl.value?.focus()
    return
  }
  if (!(await ensureSavedBeforeLeave())) return

  clearAutosaveTimer()
  isCreating.value = true
  activeId.value = null
  draft.value = ''
  savedDraft.value = ''
  selectedText.value = ''
  saveError.value = null
  lastSavedLabel.value = null
  viewMode.value = viewMode.value === 'split' ? 'split' : 'edit'
  mobilePane.value = 'detail'

  await nextTick()
  draftEl.value?.focus()
}

async function setMode(next: ViewMode): Promise<void> {
  if (viewMode.value === next) return
  viewMode.value = next
  if (next === 'edit' || next === 'split') {
    await nextTick()
    draftEl.value?.focus()
  }
  if (next === 'read' || next === 'split') {
    await refreshPreview()
  }
}

async function navigateWithQuery(overrides: {
  page?: number | null
  tag?: string | null
  keyword?: string | null
}): Promise<void> {
  await router.push({
    path: areaPath('admin', '/notes'),
    query: buildQuery(overrides),
  })
}

function filterByTag(tag: string): void {
  const next = tag === activeTag.value ? '' : tag
  void navigateWithQuery({ tag: next || null, page: 1 })
}

function clearAllFilters(): void {
  searchInput.value = ''
  void navigateWithQuery({ tag: null, keyword: null, page: 1 })
}

function clearSearch(): void {
  if (searchTimer !== undefined) window.clearTimeout(searchTimer)
  searchInput.value = ''
  if (activeKeyword.value) {
    void navigateWithQuery({ keyword: null, page: 1 })
  }
}

function onSearchInput(): void {
  if (searchTimer !== undefined) window.clearTimeout(searchTimer)
  searchTimer = window.setTimeout(() => {
    const trimmed = searchInput.value.trim()
    if (trimmed === activeKeyword.value) return
    void navigateWithQuery({ keyword: trimmed || null, page: 1 })
  }, SEARCH_DEBOUNCE_MS)
}

function goPage(nextPage: number): void {
  void navigateWithQuery({ page: nextPage })
}

async function backToListMobile(): Promise<void> {
  if (dirty.value && draft.value.trim()) {
    await save({ manual: false })
  }
  mobilePane.value = 'list'
}

async function removeCurrent(): Promise<void> {
  if (isCreating.value) {
    if (draft.value.trim()) {
      const confirmed = await dialog.confirm({
        title: '丢弃这条新笔记草稿？',
        tone: 'danger',
        confirmText: '丢弃',
      })
      if (!confirmed) return
    }
    clearAutosaveTimer()
    isCreating.value = false
    draft.value = ''
    savedDraft.value = ''
    saveError.value = null
    lastSavedLabel.value = null
    mobilePane.value = 'list'
    if (notes.value.length > 0 && isDesktopViewport()) {
      applyNoteToWorkspace(notes.value[0], { mode: 'read', openMobile: false })
    }
    return
  }

  const target = activeNote.value
  if (!target) return
  if (!(await dialog.confirm({ title: '删除这条笔记？', tone: 'danger', confirmText: '删除' }))) {
    return
  }

  const backupContent = draft.value.trim() ? draft.value : target.content
  const currentIdx = notes.value.findIndex((n) => n.id === target.id)
  clearAutosaveTimer()

  try {
    await deleteNote(target.id)
    notes.value = notes.value.filter((n) => n.id !== target.id)
    total.value = Math.max(0, total.value - 1)
    activeId.value = null
    draft.value = ''
    savedDraft.value = ''
    saveError.value = null
    lastSavedLabel.value = null

    if (notes.value.length > 0 && isDesktopViewport()) {
      const nextNote = notes.value[Math.min(currentIdx, notes.value.length - 1)]
      applyNoteToWorkspace(nextNote, { mode: 'read', openMobile: false })
    } else {
      mobilePane.value = 'list'
    }

    toast.success('已删除笔记', {
      action: { label: '撤销', handler: () => void restoreNote(backupContent) },
      duration: 8000,
    })

    if (notes.value.length === 0 && page.value > 1) {
      void router.replace({
        path: areaPath('admin', '/notes'),
        query: buildQuery({ page: page.value - 1 }),
      })
    } else {
      void load({ silent: true })
    }
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '删除失败')
  }
}

async function restoreNote(content: string): Promise<void> {
  try {
    const restored = await createNote({ content })
    upsertLocalNote(restored, true)
    applyNoteToWorkspace(restored, { mode: 'read', openMobile: true })
    toast.success('笔记已恢复')
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '恢复失败')
  }
}

async function copyCurrent(): Promise<void> {
  const text = draft.value
  if (!text) return
  try {
    await navigator.clipboard.writeText(text)
    toast.success('已复制 Markdown 内容')
  } catch {
    toast.error('复制失败，请手动选中复制')
  }
}

// ---------------- 编辑器辅助（选区、AI、Tab 缩进、快捷键） ----------------

function syncSelection(): void {
  const el = draftEl.value
  if (!el) {
    selectedText.value = ''
    return
  }
  selectionStart.value = el.selectionStart
  selectedText.value =
    el.selectionStart !== el.selectionEnd ? el.value.slice(el.selectionStart, el.selectionEnd) : ''
}

function onEditorKeydown(event: KeyboardEvent): void {
  if (event.key === 'Tab' && !event.shiftKey) {
    const el = draftEl.value
    if (!el) return
    event.preventDefault()
    const { selectionStart, selectionEnd, value } = el
    draft.value = `${value.slice(0, selectionStart)}  ${value.slice(selectionEnd)}`
    void nextTick(() => {
      el.selectionStart = el.selectionEnd = selectionStart + 2
      syncSelection()
    })
  }
}

function applyAI(payload: { text: string; mode: 'summary' | 'rewrite' }): void {
  tools.value?.checkpoint('AI 应用前')
  if (payload.mode === 'summary') {
    draft.value = [`> ${payload.text}`, draft.value].join('\n\n').trim()
    toast.success('已插入摘要')
    return
  }
  if (selectedText.value) {
    const start = selectionStart.value
    const end = start + selectedText.value.length
    if (draft.value.slice(start, end) !== selectedText.value) return
    draft.value = draft.value.slice(0, start) + payload.text + draft.value.slice(end)
  } else {
    draft.value = payload.text
  }
  selectedText.value = ''
  toast.success('已应用改写')
}

function onWindowKeydown(event: KeyboardEvent): void {
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 's') {
    if (!hasSelection.value) return
    event.preventDefault()
    void save({ manual: true })
  }
}

function onQuickNoteSaved(): void {
  void load({ silent: true })
}

function beforeUnload(event: BeforeUnloadEvent): void {
  if (!dirty.value) return
  event.preventDefault()
  event.returnValue = ''
}

// ---------------- Watchers & 生命周期 ----------------

watch(draft, () => {
  selectedText.value = ''
  if (!hasSelection.value) return
  if (dirty.value) {
    saveError.value = null
    scheduleAutosave()
  } else {
    clearAutosaveTimer()
  }
  schedulePreview()
})

watch(
  () => [route.query.page, route.query.tag, route.query.keyword, route.query.selected],
  async () => {
    searchInput.value = activeKeyword.value
    await load({ autoSelect: true })
  },
)

onMounted(async () => {
  setPageMeta({ title: '笔记' })
  window.addEventListener('keydown', onWindowKeydown)
  window.addEventListener('beforeunload', beforeUnload)
  window.addEventListener('qingci:note-saved', onQuickNoteSaved)
  await load({ autoSelect: true })
})

onUnmounted(() => {
  clearAutosaveTimer()
  if (previewTimer !== undefined) window.clearTimeout(previewTimer)
  if (searchTimer !== undefined) window.clearTimeout(searchTimer)
  window.removeEventListener('keydown', onWindowKeydown)
  window.removeEventListener('beforeunload', beforeUnload)
  window.removeEventListener('qingci:note-saved', onQuickNoteSaved)
})

onBeforeRouteLeave(ensureSavedBeforeLeave)
onBeforeRouteUpdate(async () => {
  const ok = await ensureSavedBeforeLeave()
  if (!ok) searchInput.value = activeKeyword.value
  return ok
})
</script>

<template>
  <ContentPage area="admin" :data-list-ready="!initialLoading">
    <AdminNav />

    <header class="head">
      <div class="head__title">
        <h1 class="title">笔记</h1>
        <span class="head__count">共 {{ total }} 条</span>
      </div>
      <div class="head__actions">
        <span class="head__hint">Ctrl/⌘ + K 随手记</span>
        <button class="button button--primary" type="button" @click="startNewNote">
          新建笔记
        </button>
      </div>
    </header>

    <div v-if="recovery" class="recovery">
      <span>发现未保存的笔记 · {{ recovery.slice(0, 36) }}</span>
      <button class="link" type="button" :disabled="dirty || saving" @click="recoverCopy">恢复为新笔记</button>
      <button class="link" type="button" @click="dismissRecovery">丢弃副本</button>
    </div>
    <section class="workbench" :data-mobile-pane="mobilePane">
      <!-- 左栏：搜索、标签筛选、笔记清单 -->
      <aside class="sidebar" aria-label="笔记列表">
        <div class="sidebar__search">
          <input
            v-model="searchInput"
            class="search-input"
            type="search"
            placeholder="搜索笔记内容或 #标签…"
            aria-label="搜索笔记"
            @input="onSearchInput"
          />
          <button
            v-if="searchInput"
            class="search-clear"
            type="button"
            aria-label="清除搜索"
            @click="clearSearch"
          >
            ×
          </button>
        </div>

        <div v-if="availableTags.length || activeTag" class="sidebar__tags" role="group" aria-label="按标签筛选">
          <button
            class="tag-chip"
            :class="{ 'is-active': !activeTag }"
            type="button"
            @click="filterByTag('')"
          >
            全部
          </button>
          <button
            v-for="item in availableTags"
            :key="item.tag"
            class="tag-chip"
            :class="{ 'is-active': item.tag === activeTag }"
            type="button"
            @click="filterByTag(item.tag)"
          >
            #{{ item.tag }}
          </button>
        </div>

        <div v-if="activeTag || activeKeyword" class="sidebar__active-filter">
          <span>
            筛选：
            <strong v-if="activeTag">#{{ activeTag }}</strong>
            <strong v-if="activeKeyword">“{{ activeKeyword }}”</strong>
          </span>
          <button class="link" type="button" @click="clearAllFilters">清除</button>
        </div>

        <div class="sidebar__scroll scroller">
          <p v-if="listError" class="sidebar__error">
            <span>{{ listError }}</span>
            <button class="link" type="button" @click="load()">重试</button>
          </p>

          <PageState v-if="initialLoading" kind="loading" title="正在加载笔记" />

          <template v-else>
            <button
              v-if="isCreating"
              class="note-item note-item--draft is-active"
              type="button"
              @click="mobilePane = 'detail'"
            >
              <div class="note-item__top">
                <span class="note-item__title">{{ draftPreviewTitle }}</span>
                <span class="note-item__badge">新建中</span>
              </div>
              <p class="note-item__meta">尚未保存到服务器</p>
            </button>

            <PageState
              v-if="!listItems.length && !isCreating"
              kind="empty"
              :title="activeTag || activeKeyword ? '没有匹配的笔记' : '还没有笔记'"
              :description="
                activeTag || activeKeyword
                  ? '试试更换关键词或清除筛选条件。'
                  : '点击右上角「新建笔记」，或按 Ctrl/⌘ + K 随手记。'
              "
            />

            <ul v-else-if="listItems.length" class="note-list">
              <li v-for="{ note, preview } in listItems" :key="note.id">
                <button
                  class="note-item"
                  :class="{ 'is-active': !isCreating && activeId === note.id }"
                  type="button"
                  @click="selectNote(note)"
                >
                  <div class="note-item__top">
                    <span class="note-item__title">{{ preview.title }}</span>
                  </div>
                  <p v-if="preview.excerpt" class="note-item__excerpt">{{ preview.excerpt }}</p>
                  <div class="note-item__foot">
                    <span class="note-item__time">{{ formatDateTime(note.updated_at) }}</span>
                    <span v-if="note.tags.length" class="note-item__tags">
                      <span
                        v-for="tag in note.tags.slice(0, 3)"
                        :key="tag"
                        class="note-item__tag"
                        @click.stop="filterByTag(tag)"
                      >
                        #{{ tag }}
                      </span>
                      <span v-if="note.tags.length > 3" class="note-item__tag-more">
                        +{{ note.tags.length - 3 }}
                      </span>
                    </span>
                  </div>
                </button>
              </li>
            </ul>
          </template>
        </div>

        <div v-if="totalPages > 1" class="sidebar__pager">
          <Pagination :page="page" :total-pages="totalPages" @change="goPage" />
        </div>
      </aside>

      <!-- 右栏：阅读与编辑一体工作区 -->
      <section class="workspace" aria-label="笔记内容区">
        <div v-if="!hasSelection" class="workspace__empty">
          <PageState
            kind="empty"
            title="选择一条笔记开始阅读或编辑"
            description="支持 Markdown 实时渲染、#标签自动归类与停笔 2 秒自动保存。"
          >
            <button class="button button--primary" type="button" @click="startNewNote">
              新建笔记
            </button>
          </PageState>
        </div>

        <template v-else>
          <header class="workspace__head">
            <div class="workspace__meta">
              <button class="link back-btn" type="button" @click="backToListMobile">
                ← 返回列表
              </button>
              <span class="workspace__time">
                {{
                  isCreating
                    ? '新建笔记'
                    : activeNote?.updated_at
                      ? `更新于 ${formatDateTime(activeNote.updated_at)}`
                      : '已加载'
                }}
              </span>
              <span class="workspace__chars">{{ liveChars }} 字</span>
              <SaveStatus :saving="saving" :dirty="dirty" :failed="!!saveError"
                :saved-at="lastSavedLabel" @retry="save({ manual: true })" />
            </div>

            <div class="workspace__controls">
              <div class="segmented" role="group" aria-label="视图模式">
                <button
                  class="segmented__btn"
                  :class="{ 'is-active': viewMode === 'read' }"
                  type="button"
                  @click="setMode('read')"
                >
                  阅读
                </button>
                <button
                  class="segmented__btn segmented__btn--split"
                  :class="{ 'is-active': viewMode === 'split' }"
                  type="button"
                  @click="setMode('split')"
                >
                  分屏
                </button>
                <button
                  class="segmented__btn"
                  :class="{ 'is-active': viewMode === 'edit' }"
                  type="button"
                  @click="setMode('edit')"
                >
                  编辑
                </button>
              </div>

              <div class="workspace__actions">
                <button
                  class="button button--sm button--primary"
                  type="button"
                  :disabled="saving || !dirty || !draft.trim()"
                  @click="save({ manual: true })"
                >
                  保存
                </button>
                <button
                  class="button button--sm"
                  type="button"
                  :disabled="!draft"
                  @click="copyCurrent"
                >
                  复制
                </button>
                <button class="button button--sm button--danger" type="button" @click="removeCurrent">
                  {{ isCreating ? '丢弃' : '删除' }}
                </button>
              </div>
            </div>
          </header>

          <div v-if="liveTags.length" class="workspace__tags">
            <button
              v-for="tag in liveTags"
              :key="tag"
              class="tag"
              :class="{ 'is-active': tag === activeTag }"
              type="button"
              @click="filterByTag(tag)"
            >
              #{{ tag }}
            </button>
          </div>

          <MarkdownTools hide-count :key="activeId ?? 'new'" ref="tools" v-model="draft" :input="draftEl"
            :preview="viewMode === 'split' ? previewEl : null" />
          <div class="workspace__body" :class="`is-${viewMode}`">
            <div v-if="viewMode === 'edit' || viewMode === 'split'" class="pane pane--editor">
              <textarea
                ref="draftEl"
                v-model="draft"
                class="editor-textarea scroller"
                placeholder="写点什么… 支持 Markdown 语法与 #标签自动归类"
                @keydown="onEditorKeydown"
                @select="syncSelection"
                @keyup="syncSelection"
                @mouseup="syncSelection"
              />
            </div>

            <div
              v-if="viewMode === 'read' || viewMode === 'split'"
              ref="previewEl" class="pane pane--reader scroller"
              :title="viewMode === 'read' ? '双击进入编辑' : undefined"
              @dblclick="viewMode === 'read' && setMode('edit')"
            >
              <p v-if="!draft.trim()" class="reader-empty">暂无内容，切到「编辑」开始书写。</p>
              <!-- 渲染结果已过 markdown-it(html:false) + DOMPurify，v-html 安全 -->
              <div v-else class="markdown reader-markdown" v-html="renderedHtml" />
            </div>
          </div>

          <footer class="workspace__footer">
            <AiTextAssist
              :text="aiSource"
              :document-text="draft"
              :target="[activeId, viewMode, selectedText ? selectionStart : null].join(':')"
              empty-hint="先写点内容"
              :apply-labels="aiApplyLabels"
              @apply="applyAI"
            />
            <p class="workspace__hint">
              Ctrl/⌘ + S 立即保存 · 停笔 2 秒自动保存 · 编辑区 Tab 缩进 · 阅读态双击可编辑
            </p>
          </footer>
        </template>
      </section>
    </section>
  </ContentPage>
</template>

<style scoped>
.recovery { display: flex; gap: .75rem; align-items: center; flex-wrap: wrap; margin-bottom: .75rem; font-size: .875rem; overflow-wrap: anywhere; }

.head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  margin-bottom: 1rem;
}

.head__title {
  display: flex;
  align-items: baseline;
  gap: 0.65rem;
}

.head__count {
  font-size: var(--text-xs);
  color: var(--color-text-dim);
  font-variant-numeric: tabular-nums;
}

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

/* 双栏工作台 */
.workbench {
  display: grid;
  grid-template-columns: minmax(17.5rem, 21.5rem) minmax(0, 1fr);
  height: calc(100dvh - 10.5rem);
  min-height: 32rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  background: var(--color-surface);
  box-shadow: var(--shadow-card);
  overflow: hidden;
}

/* 滚动条统一样式（按 Modern Web Guidance 标准属性 + WebKit 兜底） */
.scroller {
  --scrollbar-thumb: rgba(211, 188, 142, 0.28);
  --scrollbar-track: transparent;
  scrollbar-width: thin;
  scrollbar-color: var(--scrollbar-thumb) var(--scrollbar-track);
}

@supports not (scrollbar-color: auto) {
  .scroller {
    scrollbar-width: auto;
  }

  .scroller::-webkit-scrollbar {
    width: 6px;
    height: 6px;
  }

  .scroller::-webkit-scrollbar-thumb {
    border-radius: 9999px;
    background: var(--scrollbar-thumb);
  }

  .scroller::-webkit-scrollbar-track {
    background: var(--scrollbar-track);
  }
}

/* ---------------- 左栏 ---------------- */

.sidebar {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  border-right: 1px solid var(--color-border-soft);
  background: rgba(15, 17, 23, 0.45);
}

.sidebar__search {
  position: relative;
  padding: 0.75rem 0.75rem 0.5rem;
}

.search-input {
  width: 100%;
  padding: 0.48rem 2rem 0.48rem 0.75rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-input);
  color: var(--color-text);
  font-size: var(--text-sm);
}

.search-input:focus {
  outline: none;
  border-color: var(--color-accent-border);
}

.search-clear {
  position: absolute;
  top: 50%;
  right: 1.1rem;
  transform: translateY(-28%);
  width: 1.35rem;
  height: 1.35rem;
  border: 0;
  border-radius: 50%;
  background: transparent;
  color: var(--color-text-dim);
  font-size: 1rem;
  line-height: 1;
  cursor: pointer;
}

.search-clear:hover {
  color: var(--color-text);
  background: var(--color-hover);
}

.sidebar__tags {
  display: flex;
  flex-wrap: nowrap;
  gap: 0.35rem;
  padding: 0.2rem 0.75rem 0.6rem;
  overflow-x: auto;
  scrollbar-width: none;
}

.sidebar__tags::-webkit-scrollbar {
  display: none;
}

.tag-chip {
  flex-shrink: 0;
  padding: 0.16rem 0.55rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-pill);
  background: transparent;
  color: var(--color-text-muted);
  font-size: var(--text-xs);
  cursor: pointer;
  transition:
    color 0.15s ease,
    border-color 0.15s ease,
    background 0.15s ease;
}

.tag-chip:hover {
  color: var(--color-text);
  border-color: var(--color-border);
  background: var(--color-hover);
}

.tag-chip.is-active {
  border-color: var(--color-accent-border);
  background: var(--color-accent-soft);
  color: var(--color-accent);
}

.sidebar__active-filter {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  padding: 0.35rem 0.85rem;
  border-top: 1px solid var(--color-border-soft);
  border-bottom: 1px solid var(--color-border-soft);
  background: var(--color-accent-soft);
  font-size: var(--text-xs);
  color: var(--color-text-secondary);
}

.sidebar__active-filter strong {
  color: var(--color-accent);
  font-weight: 500;
}

.sidebar__scroll {
  flex: 1;
  min-height: 0;
  padding: 0.35rem 0.5rem;
  overflow-y: auto;
}

.sidebar__error {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  margin: 0.4rem 0.35rem;
  padding: 0.5rem 0.65rem;
  border-radius: var(--radius-sm);
  background: var(--color-danger-bg);
  color: var(--color-danger);
  font-size: var(--text-xs);
}

.note-list {
  margin: 0;
  padding: 0;
  list-style: none;
  display: flex;
  flex-direction: column;
  gap: 0.25rem;
}

.note-item {
  display: block;
  width: 100%;
  padding: 0.65rem 0.75rem;
  border: 1px solid transparent;
  border-radius: var(--radius-sm);
  background: transparent;
  color: inherit;
  text-align: left;
  cursor: pointer;
  transition:
    background 0.15s ease,
    border-color 0.15s ease;
}

.note-item:hover {
  background: var(--color-hover);
}

.note-item.is-active {
  border-color: var(--color-accent-border);
  background: var(--color-accent-soft);
}

.note-item--draft {
  margin-bottom: 0.25rem;
}

.note-item__top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
}

.note-item__title {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: var(--text-sm);
  font-weight: 600;
  color: var(--color-text);
}

.note-item__badge {
  flex-shrink: 0;
  padding: 0.08rem 0.4rem;
  border-radius: var(--radius-xs);
  background: var(--color-warn-bg);
  color: var(--color-warn);
  font-size: 0.6875rem;
}

.note-item__excerpt {
  display: -webkit-box;
  margin: 0.25rem 0 0;
  overflow: hidden;
  font-size: var(--text-xs);
  line-height: 1.5;
  color: var(--color-text-muted);
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
}

.note-item__meta {
  margin: 0.25rem 0 0;
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}

.note-item__foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  margin-top: 0.4rem;
  font-size: 0.7rem;
  color: var(--color-text-dim);
}

.note-item__time {
  flex-shrink: 0;
  font-variant-numeric: tabular-nums;
}

.note-item__tags {
  display: flex;
  align-items: center;
  gap: 0.35rem;
  min-width: 0;
  overflow: hidden;
}

.note-item__tag {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--color-accent);
  opacity: 0.85;
}

.note-item__tag:hover {
  opacity: 1;
  text-decoration: underline;
}

.note-item__tag-more {
  flex-shrink: 0;
  color: var(--color-text-dim);
}

.sidebar__pager {
  padding: 0.45rem 0.65rem;
  border-top: 1px solid var(--color-border-soft);
}

.sidebar__pager :deep(.pager) {
  margin-top: 0;
}

/* ---------------- 右栏工作区 ---------------- */

.workspace {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
}

.workspace__empty {
  display: flex;
  align-items: center;
  justify-content: center;
  flex: 1;
  padding: 2rem;
}

.workspace__head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.65rem;
  padding: 0.75rem 1.1rem;
  border-bottom: 1px solid var(--color-border-soft);
  background: rgba(255, 255, 255, 0.015);
}

.workspace__meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.65rem;
  font-size: var(--text-xs);
  color: var(--color-text-dim);
  font-variant-numeric: tabular-nums;
}

.back-btn {
  display: none;
}

.workspace__chars {
  padding: 0.1rem 0.4rem;
  border-radius: var(--radius-xs);
  background: var(--color-surface-soft);
  color: var(--color-text-muted);
}

.workspace__controls {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
}

.segmented {
  display: inline-flex;
  padding: 0.18rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-input);
}

.segmented__btn {
  padding: 0.24rem 0.65rem;
  border: 0;
  border-radius: calc(var(--radius-sm) - 2px);
  background: transparent;
  color: var(--color-text-muted);
  font-size: var(--text-xs);
  cursor: pointer;
  transition:
    color 0.15s ease,
    background 0.15s ease;
}

.segmented__btn:hover {
  color: var(--color-text);
}

.segmented__btn.is-active {
  background: var(--color-accent-soft);
  color: var(--color-accent);
  font-weight: 600;
}

.workspace__actions {
  display: flex;
  align-items: center;
  gap: 0.4rem;
}

.workspace__tags {
  display: flex;
  flex-wrap: wrap;
  gap: 0.4rem;
  padding: 0.55rem 1.1rem 0;
}

.workspace__tags .tag {
  font: inherit;
  cursor: pointer;
}

.workspace__tags .tag.is-active {
  border-color: var(--color-accent-border);
  background: var(--color-accent-soft);
  color: var(--color-accent);
}

.workspace__body {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: minmax(0, 1fr);
}

.workspace__body.is-split {
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
}

.pane {
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.workspace__body.is-split .pane--editor {
  border-right: 1px solid var(--color-border-soft);
}

.editor-textarea {
  flex: 1;
  width: 100%;
  min-height: 12rem;
  padding: 1rem 1.15rem;
  border: 0;
  background: transparent;
  color: var(--color-text);
  font-family: var(--font-mono);
  font-size: var(--text-base);
  line-height: 1.75;
  resize: none;
}

.editor-textarea:focus {
  outline: none;
}

.pane--reader {
  padding: 1rem 1.25rem 1.5rem;
  overflow-y: auto;
  overflow-x: auto;
}

.reader-empty {
  margin: 2rem 0;
  text-align: center;
  font-size: var(--text-sm);
  color: var(--color-text-dim);
}

.workspace__footer {
  padding: 0.6rem 1.1rem 0.75rem;
  border-top: 1px solid var(--color-border-soft);
  background: rgba(15, 17, 23, 0.35);
}

.workspace__hint {
  margin: 0.4rem 0 0;
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}

.workspace__footer :deep(.ai) {
  margin-top: 0;
}

/* 低于 72rem 时隐藏分屏按钮，避免半栏过窄 */
@media (max-width: 72rem) {
  .segmented__btn--split {
    display: none;
  }
}

/* 窄屏单栏主从切换 */
@media (max-width: 58rem) {
  .workbench {
    grid-template-columns: minmax(0, 1fr);
    height: auto;
    min-height: 28rem;
  }

  .workbench[data-mobile-pane='list'] .workspace {
    display: none;
  }

  .workbench[data-mobile-pane='detail'] .sidebar {
    display: none;
  }

  .sidebar {
    border-right: 0;
    min-height: 26rem;
    max-height: 75dvh;
  }

  .workspace {
    min-height: 72dvh;
  }

  .back-btn {
    display: inline-flex;
  }

  .editor-textarea {
    min-height: 18rem;
  }
}
</style>
