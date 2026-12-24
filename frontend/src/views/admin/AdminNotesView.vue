<script setup lang="ts">
import { ArrowLeft, Copy, Plus, Search, Trash2, X } from '@lucide/vue'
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

const searchEl = ref<HTMLInputElement | null>(null)
const listEl = ref<HTMLElement | null>(null)
const backEl = ref<HTMLButtonElement | null>(null)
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

// 标题末尾的标签已经在摘要下方展示，不重复占用标题宽度。
const listItems = computed(() => notes.value.map((note) => {
  const preview = extractNotePreview(note.content)
  const title = preview.title.split(' ')
  while (title.length > 1) {
    const last = title[title.length - 1]
    if (!last.startsWith('#') || !note.tags.includes(last.slice(1))) break
    title.pop()
  }
  return { note, title: title.join(' '), excerpt: preview.excerpt }
}))

// ---------------- 工作区与编辑状态 ----------------

// 搜索、换页或保存后，当前笔记可能不在结果中，保留独立引用以免丢失正在输入的草稿。
const activeNote = ref<Note | null>(null)
const activeId = computed(() => activeNote.value?.id ?? null)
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
let listRequest: AbortController | undefined
let compactLayout: MediaQueryList | undefined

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
  return typeof window !== 'undefined' && !window.matchMedia('(max-width: 58rem)').matches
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
  listRequest?.abort()
  const request = new AbortController()
  listRequest = request
  const { silent = false, autoSelect = false } = options
  refreshing.value = !initialLoading.value
  listError.value = null

  try {
    const data = await fetchNotes({
      page: page.value,
      page_size: PAGE_SIZE,
      tag: activeTag.value || undefined,
      keyword: activeKeyword.value || undefined,
    }, request.signal)
    if (request.signal.aborted) return
    notes.value = data.items
    total.value = data.total
    if (!silent && listEl.value) listEl.value.scrollTop = 0
    if (isCreating.value || dirty.value || saving.value) return

    const requested = data.items.find(n => n.id === Number(route.query.selected))
    if (autoSelect && requested) {
      applyNoteToWorkspace(requested, { mode: 'read' })
      return
    }
    const matched = data.items.find(n => n.id === activeId.value)
    if (matched) {
      activeNote.value = matched
      if (draft.value !== matched.content) {
        draft.value = savedDraft.value = matched.content
      }
    } else if (autoSelect && data.items.length > 0 && isDesktopViewport()) {
      applyNoteToWorkspace(data.items[0], { mode: 'read', openMobile: false })
    } else if (!silent) {
      activeNote.value = null
      draft.value = savedDraft.value = ''
      mobilePane.value = 'list'
    }
  } catch (err) {
    if (request.signal.aborted) return
    listError.value = err instanceof Error ? err.message : '加载笔记失败'
  } finally {
    if (request === listRequest) {
      listRequest = undefined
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
  activeNote.value = note
  if (previewEl.value) previewEl.value.scrollTop = 0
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

  // 编辑区中的笔记也可能从不匹配变为匹配。重新对齐服务端的排序与分页。
  if (!isNewRecord) {
    void load({ silent: true })
    return
  }
  total.value += 1
  if (page.value === 1) {
    notes.value.unshift(saved)
    if (notes.value.length > PAGE_SIZE) notes.value.pop()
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
    } else {
      saved = await updateNote(targetId, { content: trimmed })
    }

    // 只标记 snapshot 为已保存，避免请求过程中用户继续输入被静默吞掉
    activeNote.value = saved
    savedDraft.value = snapshot
    lastSavedLabel.value = new Date().toLocaleTimeString()
    if (listRequest) void load({ silent: true })
    else upsertLocalNote(saved, creatingNow)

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
  if (activeId.value !== note.id) {
    if (!(await ensureSavedBeforeLeave())) return
    applyNoteToWorkspace(note, { mode: viewMode.value === 'split' ? 'split' : 'read' })
  }
  mobilePane.value = 'detail'
  await nextTick()
  if (!isDesktopViewport()) backEl.value?.focus({ preventScroll: true })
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
  activeNote.value = null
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
    mobilePane.value = 'detail'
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

async function filterByTag(tag: string): Promise<void> {
  window.clearTimeout(searchTimer)
  const next = tag === activeTag.value ? '' : tag
  await navigateWithQuery({ tag: next || null, keyword: searchInput.value.trim(), page: 1 })
  if (!isDesktopViewport() && activeTag.value === next) mobilePane.value = 'list'
}

function clearAllFilters(): void {
  window.clearTimeout(searchTimer)
  searchInput.value = ''
  void navigateWithQuery({ tag: null, keyword: null, page: 1 })
}

function clearSearch(): void {
  searchInput.value = ''
  searchEl.value?.focus()
  submitSearch()
}

function submitSearch(): void {
  window.clearTimeout(searchTimer)
  const keyword = searchInput.value.trim()
  if (keyword === activeKeyword.value) return
  // 防抖搜索只替换当前历史记录，返回键不逐字回放。
  void router.replace({ path: areaPath('admin', '/notes'), query: buildQuery({ keyword, page: 1 }) })
}

function onSearchInput(event: Event): void {
  window.clearTimeout(searchTimer)
  if ((event as InputEvent).isComposing) return
  searchTimer = window.setTimeout(submitSearch, SEARCH_DEBOUNCE_MS)
}

function moveFocus(event: KeyboardEvent): void {
  if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey) return
  const rows = Array.from(listEl.value?.querySelectorAll<HTMLButtonElement>('.note-item') ?? [])
  if (!rows.length) return
  const index = rows.findIndex(row => row === event.target)
  if (index < 0 && event.target !== searchEl.value) return
  event.preventDefault()
  if (event.key === 'ArrowUp' && index === 0) {
    searchEl.value?.focus()
    return
  }
  const next = event.key === 'Home' ? 0 : event.key === 'End' ? rows.length - 1
    : index + (event.key === 'ArrowDown' ? 1 : -1)
  rows[next]?.focus()
}

function goPage(nextPage: number): void {
  void navigateWithQuery({ page: nextPage })
}

async function backToListMobile(): Promise<void> {
  if (!(await ensureSavedBeforeLeave())) return
  mobilePane.value = 'list'
  await nextTick()
  listEl.value?.querySelector<HTMLButtonElement>('.note-item.is-active')?.focus()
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
    if (currentIdx !== -1) total.value = Math.max(0, total.value - 1)
    activeNote.value = null
    draft.value = ''
    savedDraft.value = ''
    saveError.value = null
    lastSavedLabel.value = null

    if (notes.value.length > 0 && isDesktopViewport()) {
      const nextNote = notes.value[Math.max(0, Math.min(currentIdx, notes.value.length - 1))]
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
    if (!dirty.value && !saving.value) applyNoteToWorkspace(restored, { mode: 'read', openMobile: true })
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
  if (event.isComposing) return
  if (event.key === 'Escape') {
    void setMode('read')
    void nextTick(() => previewEl.value?.focus())
  }
  if (event.key === 'Tab' && !event.shiftKey && !event.ctrlKey && !event.metaKey && !event.altKey) {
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
  const searchKey = event.key === '/' && !event.ctrlKey && !event.metaKey && !event.altKey
  const saveKey = (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 's'
  if ((!searchKey && !saveKey) || event.defaultPrevented || event.isComposing) return
  if (document.querySelector('dialog[open], [aria-modal="true"]')) return
  if (searchKey && searchEl.value?.offsetWidth) {
    if (event.target instanceof HTMLElement &&
        (event.target.isContentEditable || event.target.matches('input, textarea, select'))) return
    event.preventDefault()
    searchEl.value.focus()
    searchEl.value.select()
  }
  if (saveKey) {
    if (!hasSelection.value) return
    event.preventDefault()
    void save({ manual: true })
  }
}

function syncLayout(): void {
  if (compactLayout?.matches && viewMode.value === 'split') viewMode.value = 'edit'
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
  compactLayout = window.matchMedia('(max-width: 72rem)')
  compactLayout.addEventListener('change', syncLayout)
  window.addEventListener('keydown', onWindowKeydown)
  window.addEventListener('beforeunload', beforeUnload)
  window.addEventListener('qingci:note-saved', onQuickNoteSaved)
  await load({ autoSelect: true })
})

onUnmounted(() => {
  listRequest?.abort()
  compactLayout?.removeEventListener('change', syncLayout)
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
  <ContentPage area="admin" :data-list-ready="!initialLoading && !refreshing">

    <header class="head">
      <div class="head__title">
        <h1 class="title">笔记</h1>
        <span class="head__count" role="status">
          {{ initialLoading ? '正在加载…' : refreshing ? '正在更新…' : (activeTag || activeKeyword ? '找到 ' : '共 ') + total + ' 条' }}
        </span>
      </div>
      <div class="head__actions">
        <span class="head__hint">Ctrl/⌘ + K 随手记</span>
        <button class="button button--primary" type="button" @click="startNewNote">
          <Plus :size="17" aria-hidden="true" /> 新建笔记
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
        <form class="sidebar__search" role="search" @submit.prevent="submitSearch">
          <Search class="search-icon" :size="17" aria-hidden="true" />
          <input
            ref="searchEl"
            v-model="searchInput"
            class="search-input"
            type="search"
            maxlength="100"
            enterkeyhint="search"
            placeholder="搜索笔记内容"
            aria-label="搜索笔记"
            aria-keyshortcuts="/"
            @input="onSearchInput"
            @keydown.down="moveFocus"
            @keydown.esc="!$event.isComposing && clearSearch()"
          />
          <button
            v-if="searchInput"
            class="search-clear"
            type="button"
            aria-label="清除搜索"
            @click="clearSearch"
          >
            <X :size="16" aria-hidden="true" />
          </button>
          <kbd v-else class="search-key" aria-hidden="true">/</kbd>
        </form>

        <div v-if="availableTags.length || activeTag" class="sidebar__tags" role="group" aria-label="按标签筛选">
          <button
            class="tag-chip"
            :class="{ 'is-active': !activeTag }"
            :aria-pressed="!activeTag"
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
            :aria-pressed="item.tag === activeTag"
            :title="item.tag + ' · 本页 ' + item.count + ' 条'"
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

        <div
          ref="listEl"
          class="sidebar__scroll scroller"
          :aria-busy="initialLoading || refreshing"
          @keydown.down="moveFocus"
          @keydown.up="moveFocus"
          @keydown.home="moveFocus"
          @keydown.end="moveFocus"
        >
          <p v-if="listError" class="sidebar__error" role="alert">
            <span>{{ listError }}</span>
            <button class="link" type="button" @click="load({ autoSelect: true })">重试</button>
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
              v-if="!listItems.length && !isCreating && !listError"
              kind="empty"
              :title="activeTag || activeKeyword ? '没有匹配的笔记' : '还没有笔记'"
              :description="
                activeTag || activeKeyword
                  ? '试试更换关键词或清除筛选条件。'
                  : '点击右上角「新建笔记」，或按 Ctrl/⌘ + K 随手记。'
              "
            />

            <ul v-else-if="listItems.length" class="note-list">
              <li v-for="{ note, title, excerpt } in listItems" :key="note.id">
                <button
                  class="note-item"
                  :class="{ 'is-active': activeId === note.id }"
                  :aria-current="activeId === note.id ? 'true' : undefined"
                  type="button"
                  @click="selectNote(note)"
                >
                  <span class="note-item__title">{{ title }}</span>
                  <span v-if="excerpt" class="note-item__excerpt">{{ excerpt }}</span>
                  <time class="note-item__time" :datetime="note.updated_at ?? undefined" :title="formatDateTime(note.updated_at)">
                    {{ formatDateTime(note.updated_at).slice(5) }}
                  </time>
                </button>
                <div v-if="note.tags.length" class="note-item__tags">
                  <button
                    v-for="tag in note.tags.slice(0, 2)"
                    :key="tag"
                    class="note-item__tag"
                    type="button"
                    :aria-pressed="tag === activeTag"
                    :aria-label="'按标签筛选 ' + tag"
                    :title="'#' + tag"
                    @click="filterByTag(tag)"
                  >#{{ tag }}</button>
                  <span v-if="note.tags.length > 2" class="note-item__tag-more">
                    +{{ note.tags.length - 2 }}
                  </span>
                </div>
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
              <button ref="backEl" class="link back-btn" type="button" @click="backToListMobile">
                <ArrowLeft :size="16" aria-hidden="true" /> 返回列表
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
                  :aria-pressed="viewMode === 'read'"
                  type="button"
                  @click="setMode('read')"
                >
                  阅读
                </button>
                <button
                  class="segmented__btn segmented__btn--split"
                  :class="{ 'is-active': viewMode === 'split' }"
                  :aria-pressed="viewMode === 'split'"
                  type="button"
                  @click="setMode('split')"
                >
                  分屏
                </button>
                <button
                  class="segmented__btn"
                  :class="{ 'is-active': viewMode === 'edit' }"
                  :aria-pressed="viewMode === 'edit'"
                  type="button"
                  @click="setMode('edit')"
                >
                  编辑
                </button>
              </div>

              <div class="workspace__actions">
                <button
                  v-if="viewMode !== 'read' || dirty || saving"
                  class="button button--sm button--primary"
                  type="button"
                  aria-keyshortcuts="Control+s Meta+s"
                  :disabled="saving || !dirty || !draft.trim()"
                  @click="save({ manual: true })"
                >
                  保存
                </button>
                <button
                  class="icon-action"
                  type="button"
                  :disabled="!draft"
                  aria-label="复制"
                  title="复制 Markdown 内容"
                  @click="copyCurrent"
                >
                  <Copy :size="17" aria-hidden="true" />
                </button>
                <button
                  class="icon-action icon-action--danger"
                  type="button"
                  :aria-label="isCreating ? '丢弃' : '删除'"
                  :title="isCreating ? '丢弃草稿' : '删除笔记'"
                  :disabled="saving"
                  @click="removeCurrent"
                >
                  <Trash2 :size="17" aria-hidden="true" />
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
              :aria-pressed="tag === activeTag"
              :title="'#' + tag"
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
                aria-label="笔记正文"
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
              tabindex="0"
              aria-label="笔记预览"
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
            <p v-if="viewMode === 'read'" class="workspace__hint reader-hint">
              <span><kbd>↑</kbd> <kbd>↓</kbd> 浏览列表</span>
              <span><kbd>Enter</kbd> 打开笔记</span>
              <span>双击正文编辑</span>
            </p>
            <p v-else class="workspace__hint">
              停笔 2 秒自动保存
              <span><kbd>Ctrl/⌘ S</kbd> 保存</span>
              <span><kbd>Tab</kbd> 缩进</span>
              <span><kbd>Esc</kbd> 阅读</span>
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
  display: flex;
  align-items: center;
  margin: .85rem .85rem .55rem;
  color: var(--color-text-dim);
}

.search-input {
  width: 100%;
  min-width: 0;
  min-height: var(--tap-size);
  padding: .5rem 2.6rem .5rem 2.25rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-input);
  color: var(--color-text);
  font-size: var(--text-sm);
}

.search-input::-webkit-search-cancel-button { appearance: none; }
.search-input:focus { border-color: var(--color-accent-border); }
.search-icon { position: absolute; left: .75rem; pointer-events: none; }
.sidebar__search:focus-within .search-icon { color: var(--color-accent); }

kbd {
  border: 1px solid var(--color-border);
  padding: .08rem .33rem;
  border-radius: .3rem;
  color: var(--color-text-muted);
  font: inherit;
  font-size: .75rem;
}

.search-key { position: absolute; right: .7rem; pointer-events: none; }

.search-clear,
.icon-action {
  display: inline-grid;
  place-items: center;
  width: var(--tap-size);
  height: var(--tap-size);
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--color-text-muted);
  cursor: pointer;
}

.search-clear { position: absolute; right: 0; }
.search-clear:hover,
.icon-action:enabled:hover { color: var(--color-text); background: var(--color-hover); }
.icon-action--danger:enabled:hover { color: var(--color-danger); background: var(--color-danger-bg); }
.icon-action:disabled { opacity: .45; cursor: not-allowed; }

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

.tag-chip,
.workspace__tags .tag {
  max-width: 82%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  flex: none;
}

.tag-chip {
  min-height: 2rem;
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

.sidebar__active-filter span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.sidebar__active-filter button { flex: none; }

.sidebar__active-filter strong {
  color: var(--color-accent);
  font-weight: 500;
}

.sidebar__scroll {
  flex: 1;
  min-height: 0;
  padding: 0.35rem 0.5rem;
  overflow-y: auto;
  border-top: 1px solid var(--color-border-soft);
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

.note-list li { position: relative; min-width: 0; }

.note-item {
  position: relative;
  display: block;
  width: 100%;
  padding: .8rem .95rem .65rem;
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
  background: linear-gradient(100deg, var(--color-accent-soft), var(--color-hover));
}

.note-item.is-active::before {
  content: '';
  position: absolute;
  inset: .85rem auto .85rem 0;
  width: 3px;
  border-radius: 2px;
  background: var(--color-accent);
}

.note-item.is-active .note-item__title { color: var(--color-accent); }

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
  display: block;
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
  overflow-wrap: anywhere;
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


.note-item__time {
  display: block;
  margin-top: .45rem;
  font-variant-numeric: tabular-nums;
  font-size: .75rem;
  line-height: 1.25rem;
  color: var(--color-text-dim);
}

.note-item__tags {
  position: absolute;
  right: .75rem;
  bottom: .25rem;
  display: flex;
  align-items: center;
  max-width: calc(100% - 7.75rem);
  min-width: 0;
  gap: .35rem;
  font-size: .75rem;
}

.note-item__tag {
  padding: 0 .15rem;
  min-width: 0;
  min-height: 2.1rem;
  border: 0;
  background: transparent;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--color-accent);
  cursor: pointer;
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
  flex: none;
  overflow-x: auto;
  scrollbar-width: thin;
  gap: 0.4rem;
  padding: 0.55rem 1.1rem 0;
}

.workspace__tags .tag {
  font-size: var(--text-xs);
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
  display: flex;
  flex-wrap: wrap;
  gap: .4rem 1rem;
  margin: .2rem 0;
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}

.workspace__footer :deep(.ai) {
  margin-top: 0;
}

.reader-markdown { overflow-wrap: anywhere; }

@media (prefers-reduced-motion: no-preference) {
  .note-item.is-active::before { animation: note-accent .18s var(--ease-out); }
  .icon-action, .search-clear { transition: color .15s, background-color .15s; }
}

@keyframes note-accent { from { opacity: 0; transform: scaleY(.4); } }

/* 低于 72rem 时隐藏分屏按钮，避免半栏过窄 */
@media (max-width: 72rem) {
  .segmented__btn--split {
    display: none;
  }
}

/* 窄屏单栏主从切换 */
@media (max-width: 58rem) {
  .head__hint,
  .search-key,
  .workspace__hint span,
  .workspace__hint.reader-hint,
  .workspace__footer:has(.reader-hint):not(:has(.ai)) { display: none; }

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

  .workspace { height: max(32rem, calc(100dvh - 10rem)); overflow-y: auto; }
  .workspace__head { padding: .4rem .75rem .6rem; gap: .2rem; }
  .workspace__body { min-height: 14rem; }
  .workspace__meta, .workspace__controls { width: 100%; gap: .35rem; }
  .workspace__controls { justify-content: space-between; }
  .workspace__actions { gap: .15rem; }
  .workspace__actions .button { padding-inline: .6rem; }
  .workspace :deep(.md-tools) {
    flex: none;
    flex-wrap: nowrap;
    overflow-x: auto;
    white-space: nowrap;
    gap: 0;
    padding: .2rem .15rem;
    scrollbar-width: thin;
  }
  .workspace :deep(.md-tools > *) { flex-shrink: 0; }
  .workspace :deep(.md-tools .link) { flex: 1 0 44px; padding-inline: 0; }
  .workspace__tags { padding-inline: .75rem; }
  .workspace__tags .tag, .tag-chip, .note-item__tag { min-height: var(--tap-size); }
  .note-item__tags { bottom: 0; }
  .segmented__btn { min-width: 2.75rem; min-height: 2.75rem; padding-inline: .55rem; }
  .search-input { font-size: 1rem; }
  .back-btn { display: inline-flex; gap: .3rem; align-items: center; margin-right: auto; }
  .pane--reader, .editor-textarea { padding: .9rem; }

  .editor-textarea { min-height: 12rem; font-size: 1rem; }
}

@media (max-width: 35rem) {
  .workspace__time { display: none; }
  .workspace__meta:has(.save-badge:not(:empty)) .workspace__chars { display: none; }
}

@media (max-width: 22rem) {
  .workspace__head { padding-inline: .45rem; }
  .workspace__controls { gap: .25rem; }
  .workspace__actions .button { padding-inline: .4rem; }
}
</style>
