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

import {
  aiParseTodo,
  createTodo,
  deleteTodo,
  fetchTodos,
  setTodoStatus,
  updateTodo,
} from '../../api/workspace'
import { TODO_STATUS, type Todo } from '../../api/types'
import AdminNav from '../../components/AdminNav.vue'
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
  const reqId = ++loadRequestId
  const silent = options.silent ?? false
  if (!silent && todos.value.length === 0) {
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
    })
    if (reqId !== loadRequestId) return
    todos.value = data.items.filter((item) => !isPending(item.id))
    total.value = data.total
  } catch (err) {
    if (reqId !== loadRequestId) return
    const msg = err instanceof Error ? err.message : '加载失败'
    if (todos.value.length > 0) {
      toast.error(msg)
    } else {
      error.value = msg
    }
  } finally {
    if (reqId === loadRequestId) loading.value = false
  }
}

function setFilter(patch: Record<string, unknown>): void {
  void router.push({
    path: areaPath('admin', '/todos'),
    query: {
      ...patch,
      keyword: keywordQuery.value || undefined,
      page: undefined,
    },
  })
}

function applySearch(): void {
  if (searchTimer !== undefined) window.clearTimeout(searchTimer)
  const trimmed = searchInput.value.trim()
  if (trimmed === keywordQuery.value) return
  void router.push({
    path: areaPath('admin', '/todos'),
    query: {
      status: statusFilter.value ?? undefined,
      due: dueFilter.value || undefined,
      keyword: trimmed || undefined,
    },
  })
}

function onSearchInput(): void {
  if (searchTimer !== undefined) window.clearTimeout(searchTimer)
  searchTimer = window.setTimeout(applySearch, 300)
}

function clearSearch(): void {
  searchInput.value = ''
  applySearch()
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
  if (!form.title.trim() || busy.value) return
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
    composerRef.value?.scrollIntoView({ behavior: 'smooth', block: 'nearest' })
    await nextTick()
    titleInputRef.value?.focus()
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
  composerRef.value?.scrollIntoView({ behavior: 'smooth', block: 'nearest' })
  titleInputRef.value?.focus()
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
    await setTodoStatus(todo.id, next)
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
  if (searchTimer !== undefined) window.clearTimeout(searchTimer)
})

watch(
  () => route.query,
  () => {
    exitBatch()
    searchInput.value = keywordQuery.value
    void load()
  },
)
</script>

<template>
  <ContentPage area="admin" :data-list-ready="!loading">
    <AdminNav />

    <PageHeader title="待办" />

    <!-- 添加区收进一张卡片：AI 解析与手动填写是同一件事的两种入口，
         改版前它们分成两块、各自带边框，视觉上像两个无关的控件。 -->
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
        <button class="button" type="submit" :disabled="parsing || !nlText.trim()">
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
          @keydown.esc="editing && resetForm()"
        />
        <SelectField
          v-model.number="form.priority"
          class="composer__field"
          :options="PRIORITY_OPTIONS"
        />
        <DateTimeField v-model="form.dueLocal" class="composer__field" placeholder="截止时间（可选）" />
        <button class="button button--primary" type="submit" :disabled="busy || !form.title.trim()">
          {{ busy ? '保存中…' : editing ? '保存' : '添加' }}
        </button>
        <button v-if="editing" class="button" type="button" @click="resetForm">取消</button>
      </form>
    </section>
    <p v-if="parseError" class="hint hint--error">{{ parseError }}</p>

    <!-- 过滤 -->
    <div class="filters">
      <button
        v-for="option in [
          { label: '全部', value: null },
          { label: '待办中', value: 0 },
          { label: '已完成', value: 1 },
          { label: '已归档', value: 2 },
        ]"
        :key="option.label"
        class="chip"
        :class="{ 'is-active': statusFilter === option.value }"
        type="button"
        @click="setFilter({ status: option.value ?? undefined, due: dueFilter || undefined })"
      >
        {{ option.label }}
      </button>

      <span class="filters__gap" />

      <button
        class="chip"
        :class="{ 'is-active': dueFilter === 'today' }"
        type="button"
        @click="setFilter({ status: statusFilter ?? undefined, due: dueFilter === 'today' ? undefined : 'today' })"
      >
        今日到期
      </button>
      <button
        class="chip chip--danger"
        :class="{ 'is-active': dueFilter === 'overdue' }"
        type="button"
        @click="setFilter({ status: statusFilter ?? undefined, due: dueFilter === 'overdue' ? undefined : 'overdue' })"
      >
        已逾期
      </button>

      <span class="filters__gap" />

      <form class="search" @submit.prevent="applySearch">
        <input
          v-model="searchInput"
          class="input search__input"
          type="search"
          maxlength="100"
          placeholder="搜索待办…"
          aria-label="搜索待办"
          @input="onSearchInput"
          @search="applySearch"
        />
        <button v-if="searchInput" class="link" type="button" @click="clearSearch">清除</button>
      </form>
    </div>

    <div v-if="todos.length && !loading" class="batch">
      <button type="button" class="link" :disabled="busy || !!mutatingIds.size" @click="selecting ? exitBatch() : selecting = true">
        {{ selecting ? '退出批量' : '批量操作' }}
      </button>
      <template v-if="selecting">
        <label><input type="checkbox" :disabled="busy" :checked="selected.length === todos.length"
          :indeterminate="selected.length > 0 && selected.length < todos.length"
          @change="batchStatus = null; selected = selected.length === todos.length ? [] : todos.map(t => t.id)" />
          本页全选 · 已选 {{ selected.length }}</label>
        <button v-for="(label, status) in ['设为待办', '批量完成', '批量归档']" :key="label"
          class="button button--sm" type="button" :disabled="busy || !selected.length" @click="applyBatch(status)">{{ label }}</button>
        <button v-if="batchStatus !== null" type="button" class="link" :disabled="busy" @click="applyBatch(batchStatus)">重试失败项</button>
      </template>
    </div>
    <PageState v-if="loading" kind="loading" title="正在加载待办" />
    <PageState
      v-else-if="error && !todos.length"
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

    <ul v-else class="list">
      <li
        v-for="todo in todos"
        :key="todo.id"
        class="item"
        :class="{
          'item--done': todo.status === TODO_STATUS.DONE,
          'is-editing': form.id === todo.id || Number(route.query.selected) === todo.id,
        }"
      >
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
        <div class="item__main">
          <span class="item__title">{{ todo.title }}</span>
          <span class="item__meta">
            <span class="priority" :class="`priority--${todo.priority}`">
              {{ PRIORITY_LABELS[todo.priority] }}
            </span>
            <span v-if="todo.due_at" :class="{ 'is-overdue': todo.overdue }">
              截止 {{ formatDateTime(todo.due_at) }}
              <template v-if="todo.overdue">（已逾期）</template>
            </span>
            <span v-if="todo.status === TODO_STATUS.ARCHIVED">已归档</span>
          </span>
        </div>
        <div v-if="!selecting" class="item__actions">
          <button class="link" type="button" :disabled="busy || mutatingIds.has(todo.id)" @click="edit(todo)">编辑</button>
          <button class="link" type="button" :disabled="busy || mutatingIds.has(todo.id)" @click="archive(todo)">
            {{ todo.status === TODO_STATUS.ARCHIVED ? '取消归档' : '归档' }}
          </button>
          <button class="link link--danger" type="button" :disabled="busy || mutatingIds.has(todo.id)" @click="remove(todo)">
            删除
          </button>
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
.batch { display: flex; gap: .75rem; flex-wrap: wrap; align-items: center; margin-block: .75rem; font-size: .8125rem; }

/* ---------- 添加区 ---------- */
.composer {
  margin-bottom: 1.25rem;
  padding: 1.1rem 1.25rem 1.25rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius);
  background: var(--color-surface);
  box-shadow: var(--shadow-card);
}

/* AI 解析与手动填写同属「新增」，用虚线与主表单分开，不再各套一个边框 */
.nl {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  margin-bottom: 0.9rem;
  padding-bottom: 0.9rem;
  border-bottom: 1px dashed var(--color-border);
}

/* 视觉来自全局 `.input`，这里只放布局（自带 border/padding 会与其它输入框不一致） */
.nl__input {
  flex: 1 1 18rem;
  min-width: 0;
}

.nl__hint {
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}

.composer__form {
  display: flex;
  flex-wrap: wrap;
  gap: 0.6rem;
}

/* 输入框的**视觉**来自全局基础组件层的 `.input`（边框/底色/圆角/聚焦光晕/字号
   与 SelectField、DateTimeField 的 trigger 完全一致），这里只放布局。
   此前这里自带 `border` + `padding`，与组件 trigger 的边框叠成了「双框」——
   组件根元素（`.select` / `.dt`）是无边框 wrapper，外框会完整地套在 trigger 外面。 */
.composer__title {
  flex: 1 1 16rem;
  min-width: 0;
}

/* SelectField / DateTimeField 是**自带完整视觉**的原子控件（trigger 自带边框、
   内边距、聚焦光晕）。调用方只约束布局，**不要再加 border / padding / background**，
   否则会与组件内部的 trigger 形成同心双框。 */
.composer__field {
  flex: 0 0 11rem;
}

.filters {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.5rem;
  margin-bottom: 1rem;
}

.filters__gap {
  flex: 1;
}

.search {
  display: flex;
  align-items: center;
  gap: 0.4rem;
}

.search__input {
  width: 13rem;
}

.chip {
  padding: 0.28rem 0.75rem;
  font-size: var(--text-sm);
}

.chip--danger.is-active {
  border-color: var(--color-danger);
  color: var(--color-danger);
}

/* ---------- 清单 ---------- */
/* 待办是**清单**不是卡片：每条之间靠分隔线区分，靠 hover 反馈定位当前行。
   改成卡片会把一屏的条目数从 12 条压到 7 条，勾选效率反而下降。 */
.list {
  margin: 0;
  padding: 0;
  list-style: none;
}

.item {
  display: flex;
  align-items: flex-start;
  gap: 0.85rem;
  padding: 0.8rem 0.6rem;
  border-bottom: 1px solid var(--color-border-soft);
  border-radius: var(--radius-sm);
  transition: background 0.16s ease;
}

.item:hover {
  background: rgba(255, 255, 255, 0.025);
}

.item.is-editing {
  background: var(--color-accent-soft);
}

.item:last-child {
  border-bottom: none;
}

.item--done .item__title {
  color: var(--color-text-muted);
  text-decoration: line-through;
}

.item__check {
  margin-top: 0.25rem;
  flex-shrink: 0;
}

.item__main {
  flex: 1;
  min-width: 0;
}

.item__title {
  display: block;
  font-size: var(--text-base);
  font-weight: 500;
  line-height: 1.55;
  word-break: break-word;
}

.item__meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  margin-top: 0.3rem;
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}

@media (max-width: 48rem) {
  .composer {
    padding: 1rem;
  }

  .composer__field {
    flex: 1 1 9rem;
  }

  .item {
    flex-wrap: wrap;
  }

  .item__actions {
    width: 100%;
    padding-left: 1.85rem;
  }
}

.is-overdue {
  color: var(--color-danger);
}

.priority {
  padding: 0.05rem 0.45rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-pill);
}

.priority--3 {
  border-color: var(--color-danger-soft);
  color: var(--color-danger);
}

.priority--2 {
  border-color: var(--color-warn-soft);
  color: var(--color-warn);
}

.item__actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.1rem;
  white-space: nowrap;
}

</style>
