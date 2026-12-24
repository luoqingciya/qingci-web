<script setup lang="ts">
import PageHeader from '../../components/PageHeader.vue'
/**
 * 待办清单（规划书 10.1）：CRUD、优先级、截止时间、状态流转。
 *
 * 顶部表单兼作新建与编辑：点某条的「编辑」会把内容载入表单，避免每行都塞输入框。
 * 截止时间用 datetime-local 输入，提交前转成带偏移的 ISO 8601（服务端统一存 UTC）。
 */
import { computed, nextTick, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { AlarmClock, Archive, ArchiveRestore, CalendarDays, Clock3, Flag, ListChecks, Pencil, Plus, Search, Trash2 } from '@lucide/vue'
import AdminDisclosure from '../../components/AdminDisclosure.vue'

import {
  aiParseTodo,
  createTodo,
  deleteTodo,
  fetchTodos,
  setTodoStatus,
  updateTodo,
} from '../../api/workspace'
import { TODO_STATUS, type Todo } from '../../api/types'
import Pagination from '../../components/Pagination.vue'
import ContentPage from '../../components/ContentPage.vue'
import DateTimeField from '../../components/DateTimeField.vue'
import PageState from '../../components/PageState.vue'
import SelectField from '../../components/SelectField.vue'
import { describeAIError, useAI } from '../../composables/useAI'
import { useDelayedDelete } from '../../composables/useDelayedDelete'
import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
import { useToast } from '../../composables/useToast'
import { formatDateTime } from '../../utils/format'
import { areaPath } from '../../utils/nav'

const PAGE_SIZE = 20

const PRIORITY_LABELS: Record<number, string> = {
  0: '无',
  1: '低',
  2: '中',
  3: '高',
}

/** 自定义下拉的选项（顺序即显示顺序）。 */
const PRIORITY_OPTIONS = [
  { value: 0, label: '优先级：无' },
  { value: 1, label: '优先级：低' },
  { value: 2, label: '优先级：中' },
  { value: 3, label: '优先级：高' },
]

const route = useRoute()
const router = useRouter()

const dialog = useDialog()
const toast = useToast()

const todos = ref<Todo[]>([])
const total = ref(0)
const loading = ref(true)
const busy = ref(false)
const selecting = ref(false)
const selected = ref<number[]>([])
const batchStatus = ref<number | null>(null)
const mutatingIds = ref<Set<number>>(new Set())
const error = ref<string | null>(null)
const composerRef = ref<HTMLElement | null>(null)
const titleInputRef = ref<HTMLInputElement | null>(null)
let loadRequestId = 0
let pending: AbortController | undefined
let searchTimer: number | undefined

// 删除走「延迟提交 + 撤销」：本地先移除，6 秒后才真正调 API。
// load() 必须用 isPending 过滤——未提交期间服务器上数据还在。
const { isPending, scheduleDelete } = useDelayedDelete(deleteTodo)

const form = reactive({
  id: null as number | null,
  title: '',
  priority: 0,
  dueLocal: '',
})

const statusFilter = computed(() => {
  const raw = route.query.status
  return raw === undefined || raw === '' ? null : Number(raw)
})
const dueFilter = computed<'today' | 'overdue' | ''>(() => {
  const raw = route.query.due
  return raw === 'today' || raw === 'overdue' ? raw : ''
})
const page = computed(() => Math.max(1, Number(route.query.page ?? 1) || 1))
const keywordQuery = computed(() => String(route.query.keyword ?? '').trim())
const searchInput = ref(keywordQuery.value)
const totalPages = computed(() => Math.max(1, Math.ceil(total.value / PAGE_SIZE)))
const editing = computed(() => form.id !== null)

// ---------------- AI 自然语言解析（规划书 10.1 / 10.3） ----------------
//
// 解析结果只**预填表单**，不直接落库：AI 对时间与优先级的理解并不可靠，
// 让用户扫一眼再点「添加」比事后去列表里改便宜得多。
const { enabled: aiEnabled, statusFailed, ensureStatus } = useAI()

const nlText = ref('')
const parsing = ref(false)
const parseError = ref<string | null>(null)

async function parseNaturalLanguage(): Promise<void> {
  const text = nlText.value.trim()
  if (!text || parsing.value) return
  if (form.title.trim() || editing.value || form.dueLocal || form.priority) {
    const confirmed = await dialog.confirm({
      title: '用解析结果替换当前表单内容？',
      message: '当前尚未保存的标题、优先级和截止时间将被替换。',
      confirmText: '替换',
      cancelText: '取消',
    })
    if (!confirmed) return
  }
  parsing.value = true
  parseError.value = null
  try {
    const original = { ...form }
    const data = await aiParseTodo(text)
    if (text !== nlText.value.trim() || original.id !== form.id || original.title !== form.title ||
        original.priority !== form.priority || original.dueLocal !== form.dueLocal) {
      parseError.value = '解析期间内容已更改，请重新解析'
      return
    }
    form.id = null
    form.title = data.parsed.title
    form.priority = data.parsed.priority
    form.dueLocal = data.parsed.due_at ? toLocalInput(data.parsed.due_at) : ''
    nlText.value = ''
    await nextTick()
    titleInputRef.value?.focus()
  } catch (err) {
    parseError.value = describeAIError(err)
  } finally {
    parsing.value = false
  }
}

function toIso(localValue: string): string | null {
  if (!localValue) return null
  const date = new Date(localValue)
  return Number.isNaN(date.getTime()) ? null : date.toISOString()
}

async function load(options: { silent?: boolean } = {}): Promise<void> {
  pending?.abort()
  pending = new AbortController()
  const reqId = ++loadRequestId
  const silent = options.silent ?? false
  if (!silent) {
    loading.value = true
  }
  error.value = null
  try {
    const data = await fetchTodos({
      page: page.value,
      page_size: PAGE_SIZE,
      status: statusFilter.value ?? undefined,
      due: dueFilter.value || undefined,
      keyword: keywordQuery.value || undefined,
    }, pending.signal)
    if (reqId !== loadRequestId) return
    todos.value = data.items.filter((item) => !isPending(item.id))
    total.value = data.total
  } catch (err) {
    if (reqId !== loadRequestId) return
    const msg = err instanceof Error ? err.message : '加载失败'
    if (silent && todos.value.length > 0) {
      toast.error(msg)
    } else {
      error.value = msg
    }
  } finally {
    if (reqId === loadRequestId) {
      pending = undefined
      loading.value = false
    }
  }
}

function setFilter(patch: { status?: number; due?: string }): void {
  window.clearTimeout(searchTimer)
  void router.push({
    path: areaPath('admin', '/todos'),
    query: {
      status: statusFilter.value ?? undefined,
      due: dueFilter.value || undefined,
      ...patch,
      keyword: searchInput.value.trim() || undefined,
    },
  })
}

function applySearch(): void {
  window.clearTimeout(searchTimer)
  const trimmed = searchInput.value.trim()
  if (trimmed === keywordQuery.value) return
  void router.replace({
    query: { ...route.query, keyword: trimmed || undefined, page: undefined, selected: undefined },
  })
}

// v-model 会等到输入法完成组词，中间的拼音不发请求。
watch(searchInput, value => {
  window.clearTimeout(searchTimer)
  if (value.trim() !== keywordQuery.value) searchTimer = window.setTimeout(applySearch, 250)
})

function focusComposer() {
  const instant = window.matchMedia('(prefers-reduced-motion: reduce)').matches
  composerRef.value?.scrollIntoView({ behavior: instant ? 'instant' : 'smooth', block: 'nearest' })
  titleInputRef.value?.focus({ preventScroll: true })
}

function stepBackIfEmpty(): void {
  if (todos.value.length === 0 && page.value > 1) {
    void router.replace({
      path: areaPath('admin', '/todos'),
      query: { ...route.query, page: page.value - 1 },
    })
  }
}

function resetForm(): void {
  form.id = null
  form.title = ''
  form.priority = 0
  form.dueLocal = ''
}

async function submit(): Promise<void> {
  if (!form.title.trim() || busy.value || parsing.value) return
  const wasEditing = form.id !== null
  busy.value = true
  try {
    const payload = {
      title: form.title.trim(),
      priority: form.priority,
      due_at: toIso(form.dueLocal),
    }
    if (form.id === null) {
      await createTodo(payload)
    } else {
      await updateTodo(form.id, payload)
    }
    resetForm()
    toast.success(wasEditing ? '已更新待办' : '已添加待办')
    await load({ silent: true })
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '保存失败')
  } finally {
    busy.value = false
  }
}

async function edit(todo: Todo): Promise<void> {
  if (form.id === todo.id) {
    focusComposer()
    return
  }
  if (form.title.trim()) {
    const confirmed = await dialog.confirm({
      title: '放弃当前编辑内容？',
      message: `将载入「${todo.title}」进行编辑，当前表单未保存的输入会被替换。`,
      confirmText: '载入编辑',
      cancelText: '取消',
    })
    if (!confirmed) return
  }
  form.id = todo.id
  form.title = todo.title
  form.priority = todo.priority
  // ISO(UTC) → datetime-local 需要本地时间字符串
  form.dueLocal = todo.due_at ? toLocalInput(todo.due_at) : ''
  await nextTick()
  focusComposer()
}

function toLocalInput(iso: string): string {
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return ''
  const pad = (value: number) => String(value).padStart(2, '0')
  return (
    `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}` +
    `T${pad(date.getHours())}:${pad(date.getMinutes())}`
  )
}

/**
 * 状态变化后的本地同步（乐观更新，不再全量重拉）。
 * 更新后仍匹配当前筛选就原地替换；不匹配就移出视图并校正 total。
 *
 * 到期类筛选（今日 / 逾期）只对未完成的待办有意义——状态一变就不再匹配。
 * 前端复刻后端的到期判断容易引入时区偏差，这里保守地直接移出视图：
 * 换回「全部」筛选时它会重新出现。
 */
function applyStatusLocally(next: Todo): void {
  const index = todos.value.findIndex((item) => item.id === next.id)
  if (index === -1) return
  const stillMatches =
    (statusFilter.value === null || statusFilter.value === next.status) &&
    dueFilter.value === ''
  if (stillMatches) {
    todos.value.splice(index, 1, next)
  } else {
    todos.value.splice(index, 1)
    total.value = Math.max(0, total.value - 1)
  }
}

/**
 * 乐观改状态 + 真正的回滚。
 *
 * 回滚**不能**复用 `applyStatusLocally(todo)`：条目已经被移出数组，
 * 那里 `findIndex` 返回 -1 就直接 return 了，界面会永久少一行、计数也对不上。
 * 失败时只还原当前行，然后静默同步服务端排序。
 */
async function mutateStatus(todo: Todo, next: number): Promise<void> {
  if (mutatingIds.value.has(todo.id)) return
  const nextMutating = new Set(mutatingIds.value)
  nextMutating.add(todo.id)
  mutatingIds.value = nextMutating

  const request = loadRequestId
  applyStatusLocally({ ...todo, status: next })
  try {
    const saved = await setTodoStatus(todo.id, next)
    if (request !== loadRequestId) {
      await load({ silent: true })
    } else {
      applyStatusLocally(saved)
    }
    stepBackIfEmpty()
  } catch (err) {
    // 其他行可能已完成更新，不用旧的整页快照覆盖它们。
    if (request === loadRequestId) {
      const position = todos.value.findIndex(item => item.id === todo.id)
      if (position >= 0) todos.value.splice(position, 1, todo)
      else {
        todos.value.unshift(todo)
        total.value++
      }
    }
    await load({ silent: true })
    toast.error(err instanceof Error ? err.message : '操作失败')
  } finally {
    const after = new Set(mutatingIds.value)
    after.delete(todo.id)
    mutatingIds.value = after
  }
}

function exitBatch() {
  selecting.value = false
  selected.value = []
  batchStatus.value = null
}

async function applyBatch(status: number) {
  if (busy.value || mutatingIds.value.size || !selected.value.length) return
  const ids = todos.value.filter(todo => selected.value.includes(todo.id) && todo.status !== status).map(todo => todo.id)
  if (!ids.length) {
    toast.success('选中项已是目标状态')
    return
  }
  busy.value = true
  const query = route.fullPath
  try {
    const failed: number[] = []
    // 同时最多发四个请求。部分失败仅保留失败项，方便重试。
    for (let i = 0; i < ids.length; i += 4) {
      const group = ids.slice(i, i + 4)
      const results = await Promise.allSettled(group.map(id => setTodoStatus(id, status)))
      results.forEach((result, index) => {
        if (result.status === 'rejected') failed.push(group[index])
      })
    }
    await load({ silent: true })
    if (failed.length) toast.error('已更新 ' + (ids.length - failed.length) + ' 项，' + failed.length + ' 项失败')
    else toast.success('已更新 ' + ids.length + ' 项待办')
    if (route.fullPath !== query) return
    selected.value = failed.filter(id => todos.value.some(todo => todo.id === id))
    if (!selected.value.length) exitBatch()
    else batchStatus.value = status
    stepBackIfEmpty()
  } finally {
    busy.value = false
  }
}

async function toggleDone(todo: Todo): Promise<void> {
  const next = todo.status === TODO_STATUS.DONE ? TODO_STATUS.PENDING : TODO_STATUS.DONE
  // 乐观更新：勾选是高频操作，不能每次都等一次列表请求
  await mutateStatus(todo, next)
}

async function archive(todo: Todo): Promise<void> {
  const next =
    todo.status === TODO_STATUS.ARCHIVED ? TODO_STATUS.PENDING : TODO_STATUS.ARCHIVED
  await mutateStatus(todo, next)
}

async function remove(todo: Todo): Promise<void> {
  if (
      !(await dialog.confirm({
        title: `删除待办「${todo.title}」？`,
        tone: 'danger',
        confirmText: '删除',
      }))
    )
      return
  const index = todos.value.findIndex((item) => item.id === todo.id)
  if (index === -1) return
  todos.value.splice(index, 1)
  total.value = Math.max(0, total.value - 1)
  if (form.id === todo.id) resetForm()

  scheduleDelete(todo.id, {
    label: `已删除「${todo.title}」`,
    onUndo: () => {
      total.value += 1
      // 数据从未离开服务器，静默重新拉取即可恢复（包括被过滤掉的那条）
      void load({ silent: true })
    },
    onFail: () => {
      total.value += 1
      void load({ silent: true })
    },
  })
  stepBackIfEmpty()
}

onMounted(() => {
  setPageMeta({ title: '待办' })
  // 拉一次 AI 开关：未启用时整个自然语言入口不渲染
  void ensureStatus()
  void load()
})

onUnmounted(() => {
  loadRequestId++
  pending?.abort()
  if (searchTimer !== undefined) window.clearTimeout(searchTimer)
})

watch(
  () => route.query,
  () => {
    window.clearTimeout(searchTimer)
    exitBatch()
    searchInput.value = keywordQuery.value
    void load()
  },
)
</script>

<template>
  <ContentPage area="admin" :data-list-ready="!loading">

    <PageHeader title="待办" class="todo-head">
      <span class="total" role="status">{{ error ? '—' : loading && !todos.length ? '加载中…' : total + ' 项' }}</span>
      <button type="button" class="button batch-trigger" :aria-pressed="selecting"
        :disabled="busy || loading || !!error || !todos.length || !!mutatingIds.size"
        @click="selecting ? exitBatch() : selecting = true">
        <ListChecks :size="17" aria-hidden="true" />{{ selecting ? '退出批量' : '批量操作' }}
      </button>
    </PageHeader>

    <section ref="composerRef" class="composer">
      <!-- 自然语言解析（仅 AI 启用时出现） -->
      <button v-if="statusFailed" class="button button--sm" type="button" @click="ensureStatus">AI 状态获取失败，重试</button>
      <form v-if="aiEnabled" class="nl" @submit.prevent="parseNaturalLanguage">
        <input
          v-model="nlText"
          class="input nl__input"
          type="text"
          maxlength="500"
          placeholder="用一句话描述，如「明天下午三点前交周报，高优先级」"
        />
        <button class="button" type="submit" :disabled="busy || parsing || !nlText.trim()">
          {{ parsing ? '解析中…' : 'AI 解析' }}
        </button>
        <span class="nl__hint">解析后填入下方表单，确认无误再添加</span>
      </form>

      <!-- 新建 / 编辑 -->
      <form class="composer__form" @submit.prevent="submit">
        <input
          ref="titleInputRef"
          v-model="form.title"
          class="input composer__title" aria-label="待办标题"
          type="text"
          maxlength="255"
          placeholder="要做点什么？"
          :readonly="busy || parsing"
          @keydown.esc="!busy && editing && resetForm()"
        />
        <SelectField
          v-model.number="form.priority"
          class="composer__field priority-input"
          :disabled="busy || parsing"
          :options="PRIORITY_OPTIONS"
        />
        <DateTimeField v-model="form.dueLocal" :disabled="busy || parsing" class="composer__field due-input" placeholder="截止时间" />
        <button class="button button--primary add" type="submit" :disabled="busy || parsing || !form.title.trim()">
          <Plus v-if="!editing && !busy" :size="17" aria-hidden="true" />{{ busy ? '保存中…' : editing ? '保存' : '添加' }}
        </button>
        <button v-if="editing" class="button cancel" type="button" :disabled="busy" @click="resetForm">取消</button>
      </form>
    </section>
    <p v-if="parseError" class="hint hint--error">{{ parseError }}</p>

    <div class="filters">
      <div class="status" role="group" aria-label="待办状态">
        <button v-for="option in [
          { label: '全部', value: null },
          { label: '待办中', value: 0 },
          { label: '已完成', value: 1 },
          { label: '已归档', value: 2 },
        ]" :key="option.label" type="button" :aria-pressed="statusFilter === option.value"
          @click="setFilter({ status: option.value ?? undefined })">{{ option.label }}</button>
      </div>
      <div class="deadlines" role="group" aria-label="截止时间">
        <button type="button" :aria-pressed="dueFilter === 'today'"
          @click="setFilter({ due: dueFilter === 'today' ? undefined : 'today' })">
          <CalendarDays aria-hidden="true" />今日到期
        </button>
        <button class="late" type="button" :aria-pressed="dueFilter === 'overdue'"
          @click="setFilter({ due: dueFilter === 'overdue' ? undefined : 'overdue' })">
          <AlarmClock aria-hidden="true" />已逾期
        </button>
      </div>
      <form class="search" role="search" @submit.prevent="applySearch">
        <Search :size="16" aria-hidden="true" />
        <input v-model="searchInput" class="input" type="search" maxlength="100"
          placeholder="搜索待办" aria-label="搜索待办" aria-keyshortcuts="/" @search="applySearch" />
      </form>
    </div>

    <div v-if="selecting" class="batch">
      <label><input type="checkbox" :disabled="busy" :checked="selected.length === todos.length"
        :indeterminate="selected.length > 0 && selected.length < todos.length"
        @change="batchStatus = null; selected = selected.length === todos.length ? [] : todos.map(t => t.id)" />
        本页全选 · 已选 {{ selected.length }}</label>
      <button v-for="(label, status) in ['设为待办', '批量完成', '批量归档']" :key="label"
        class="button button--sm" type="button" :disabled="busy || !selected.length" @click="applyBatch(status)">{{ label }}</button>
      <button v-if="batchStatus !== null" type="button" class="link" :disabled="busy" @click="applyBatch(batchStatus)">重试失败项</button>
    </div>
    <PageState v-if="loading && !todos.length" kind="loading" title="正在加载待办" />
    <PageState
      v-else-if="error"
      kind="error"
      title="待办加载失败"
      :description="error"
      action-label="重试"
      @action="load"
    />
    <PageState
      v-else-if="!todos.length"
      kind="empty"
      title="没有符合条件的待办"
      :description="keywordQuery ? '换个关键词试试，或清除搜索条件。' : '可以在上方快速创建新待办，或切换筛选状态。'"
    />

    <ul v-else class="list" :aria-busy="loading" :inert="loading">
      <li
        v-for="todo in todos"
        :key="todo.id"
        class="item"
        :class="{
          'item--done': todo.status === TODO_STATUS.DONE,
          'is-editing': form.id === todo.id || Number(route.query.selected) === todo.id,
        }"
      >
        <label class="check-target">
          <input v-if="selecting" v-model="selected" type="checkbox" :value="todo.id" class="item__check"
            :aria-label="'选择 ' + todo.title" :disabled="busy" @change="batchStatus = null" />
          <input v-else
            class="item__check"
            type="checkbox"
            :checked="todo.status === TODO_STATUS.DONE"
            :disabled="busy || mutatingIds.has(todo.id)"
            :aria-label="
              todo.status === TODO_STATUS.DONE
                ? `把「${todo.title}」标记为未完成`
                : `把「${todo.title}」标记为已完成`
            "
            @change="toggleDone(todo)"
          />
        </label>
        <div class="item__main">
          <span class="item__title">{{ todo.title }}</span>
          <span v-if="todo.priority || todo.due_at || todo.status === TODO_STATUS.ARCHIVED" class="item__meta">
            <span v-if="todo.priority" class="priority" :class="'p' + todo.priority">
              <Flag aria-hidden="true" />{{ PRIORITY_LABELS[todo.priority] }}优先级
            </span>
            <time v-if="todo.due_at" :datetime="todo.due_at" :class="{ 'is-overdue': todo.overdue }">
              <Clock3 aria-hidden="true" />{{ formatDateTime(todo.due_at) }}{{ todo.overdue ? ' · 已逾期' : '' }}
            </time>
            <span v-if="todo.status === TODO_STATUS.ARCHIVED">已归档</span>
          </span>
        </div>
        <div v-if="!selecting" class="item__actions">
          <button class="edit" type="button" :aria-label="'编辑 ' + todo.title"
            :disabled="busy || mutatingIds.has(todo.id)" @click="edit(todo)">
            <Pencil :size="15" aria-hidden="true" />编辑
          </button>
          <AdminDisclosure :label="'更多操作 · ' + todo.title" actions compact>
            <button class="mobile-edit" type="button" :disabled="busy || mutatingIds.has(todo.id)" @click="edit(todo)">
              <Pencil aria-hidden="true" />编辑
            </button>
            <button type="button" :disabled="busy || mutatingIds.has(todo.id)" @click="archive(todo)">
              <component :is="todo.status === TODO_STATUS.ARCHIVED ? ArchiveRestore : Archive" aria-hidden="true" />
              {{ todo.status === TODO_STATUS.ARCHIVED ? '取消归档' : '归档' }}
            </button>
            <button class="is-danger" type="button" :disabled="busy || mutatingIds.has(todo.id)" @click="remove(todo)">
              <Trash2 aria-hidden="true" />删除
            </button>
          </AdminDisclosure>
        </div>
      </li>
    </ul>

    <Pagination
      :page="page"
      :total-pages="totalPages"
      @change="router.push({ query: { ...route.query, page: $event } })"
    />
  </ContentPage>
</template>

<style scoped>
.todo-head { justify-content:flex-start; gap:.8rem; }
.total { color:var(--color-text-muted); font-size:var(--text-sm); font-variant-numeric:tabular-nums; }
.batch-trigger { margin-left:auto; }
.batch-trigger[aria-pressed=true] { color:var(--color-accent); border-color:var(--color-accent-border); }
.composer {
  padding:1rem; border:1px solid var(--color-border); border-radius:var(--radius-lg);
  background:linear-gradient(112deg,#fff3cd06,transparent 66%),var(--color-surface);
  box-shadow:var(--shadow-card); scroll-margin-top:var(--admin-scroll-top);
}
.composer__form, .nl, .filters, .batch, .item, .item__meta, .item__actions, .status, .deadlines {
  display:flex; align-items:center; gap:.65rem;
}
.composer__title, .nl__input { flex:1; min-width:0; }
.priority-input { flex:0 0 9rem; }
.due-input { flex:0 0 12.75rem; }
.nl { padding-bottom:.9rem; margin-bottom:.9rem; border-bottom:1px dashed var(--color-border); flex-wrap:wrap; }
.nl__hint { font-size:var(--text-xs); color:var(--color-text-muted); }
.hint--error { color:var(--color-danger); }
.filters { margin:1.5rem 0 .9rem; flex-wrap:wrap; }
.status {
  border:1px solid var(--color-border-soft); padding:.2rem; gap:.1rem;
  background:var(--color-surface); border-radius:var(--radius-md);
}
.filters button, .edit {
  display:inline-flex; align-items:center; justify-content:center; gap:.4rem; padding:.35rem .8rem;
  min-height:var(--tap-size); white-space:nowrap; color:var(--color-text-muted); background:transparent;
  font:inherit; font-size:var(--text-sm); cursor:pointer; border:0; border-radius:var(--radius-sm);
}
.filters button:hover, .edit:hover { background:var(--color-hover); color:var(--color-text); }
.filters button[aria-pressed=true] { color:var(--color-accent); background:var(--color-accent-soft); font-weight:600; }
.filters button.late[aria-pressed=true] { color:var(--color-danger); background:var(--color-danger-bg); }
.deadlines { gap:0; }
.deadlines svg { width:1rem; height:1rem; }
.search { position:relative; flex:1; min-width:8rem; margin-left:auto; max-width:16rem; }
.search svg { position:absolute; top:50%; left:.8rem; transform:translateY(-50%); pointer-events:none; color:var(--color-text-muted); }
.search .input { width:100%; padding-left:2.3rem; }
.batch { flex-wrap:wrap; margin-bottom:1rem; font-size:var(--text-sm); }
.batch label { display:flex; align-items:center; gap:.6rem; margin-right:auto; cursor:pointer; min-height:var(--tap-size); }
.list {
  margin:0; padding:0; list-style:none; background:var(--color-surface);
  box-shadow:var(--shadow-card); border-radius:var(--radius-lg); border:1px solid var(--color-border-soft);
}
.list[aria-busy=true] { opacity:.64; }
.item { padding:1.05rem 1.25rem; gap:1rem; min-height:4.5rem; }
.item + .item { border-top:1px solid var(--color-border-soft); }
.item:first-child { border-radius:var(--radius-lg) var(--radius-lg) 0 0; }
.item:last-child { border-bottom-left-radius:var(--radius-lg); border-bottom-right-radius:var(--radius-lg); }
.item:is(:hover,:focus-within) { background:var(--color-hover); }
.item.is-editing { background:var(--color-accent-soft); }
.item__main { flex:1; min-width:0; }
.item__title { font-weight:500; line-height:1.55; overflow-wrap:anywhere; }
.item--done .item__title { color:var(--color-text-dim); text-decoration:line-through; }
.item__meta { flex-wrap:wrap; gap:.3rem 1rem; margin-top:.32rem; font-size:var(--text-xs); color:var(--color-text-muted); }
.item__meta > * { display:inline-flex; align-items:center; gap:.35rem; }
.item__meta svg { width:.85rem; height:.85rem; }
.priority svg { fill:currentColor; fill-opacity:.18; }
.p1 { color:#98c8bc; }
.p2 { color:var(--color-warn); }
.p3, .is-overdue { color:var(--color-danger); }
.item__actions { gap:.15rem; }
.check-target { display:grid; place-items:center; width:2.75rem; min-height:2.75rem; margin-inline:-.75rem; cursor:pointer; }
.item__check { cursor:pointer; }
.item__actions :deep(.options button.mobile-edit) { display:none; }
@media (prefers-reduced-motion:no-preference) {
  .list { transition:opacity .14s .12s; }
  .item, .filters button, .edit { transition:background-color .15s, color .15s; }
}
@media(max-width:72rem) {
  .composer__form { display:grid; grid-template-columns:9rem minmax(0,1fr) auto auto; }
  .composer__title { grid-area:1 / 1 / 2 / -1; }
  .composer__form:has(.cancel) .due-input { grid-column:2 / 3; }
  .due-input { grid-column:2 / 4; }
  .filters { gap:.5rem; }
  .status button, .deadlines button { padding-inline:.63rem; }
}
@media(max-width:60rem) and (min-width:48rem) {
  .composer__form { display:flex; }
}
@media(max-width:47.99rem) {
  .composer { padding:.75rem; }
  .composer__form { display:grid; gap:.6rem; grid-template-columns:minmax(0, 2fr) minmax(0,1fr) auto; }
  .composer__title { grid-column:1 / 3; }
  .composer__form .add { grid-area:1 / 3; padding-inline:.8rem; }
  .priority-input { grid-area:2 / 1; }
  .composer__form .due-input { grid-area:2 / 2 / 3 / -1; }
  .composer__form:has(.cancel) .due-input { grid-column:2 / -1; }
  .composer__form .cancel { grid-column:1 / -1; }
  .composer__field :deep(button) { padding-inline:.65rem; font-size:var(--text-sm); }
  .filters { margin:1rem 0 .6rem; gap:.45rem .5rem; }
  .status { width:100%; }
  .status button { flex:1; padding-inline:.25rem; }
  .deadlines button { padding-inline:.4rem; gap:.25rem; }
  .search { min-width:6rem; max-width:none; }
  .item { padding:.9rem .6rem .9rem .9rem; gap:.7rem; }
  .item__meta { gap:.17rem .7rem; font-size:.76rem; }
  .item__actions .edit { display:none; }
  .item__actions :deep(.options button.mobile-edit) { display:flex; }
}
@media(max-width:23rem) {
  .composer__form { grid-template-columns:7.5rem minmax(0,1fr) auto; }
  .composer__form .add svg, .deadlines svg { display:none; }
  .composer__field :deep(button) { padding-inline:.5rem; font-size:.81rem; }
  .search .input { padding-left:.6rem; }
  .search svg { display:none; }
}
</style>
