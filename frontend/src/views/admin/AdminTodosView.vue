<script setup lang="ts">
/**
 * 待办清单（规划书 10.1）：CRUD、优先级、截止时间、状态流转。
 *
 * 顶部表单兼作新建与编辑：点某条的「编辑」会把内容载入表单，避免每行都塞输入框。
 * 截止时间用 datetime-local 输入，提交前转成带偏移的 ISO 8601（服务端统一存 UTC）。
 */
import { computed, onMounted, reactive, ref, watch } from 'vue'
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
import ContentPage from '../../components/ContentPage.vue'
import { describeAIError, useAI } from '../../composables/useAI'
import { setPageMeta } from '../../composables/usePageMeta'
import { formatDateTime } from '../../utils/format'
import { areaPath } from '../../utils/nav'

const PAGE_SIZE = 20

const PRIORITY_LABELS: Record<number, string> = {
  0: '无',
  1: '低',
  2: '中',
  3: '高',
}

const route = useRoute()
const router = useRouter()

const todos = ref<Todo[]>([])
const total = ref(0)
const loading = ref(true)
const busy = ref(false)
const error = ref<string | null>(null)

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
const page = computed(() => Number(route.query.page ?? 1) || 1)
const totalPages = computed(() => Math.max(1, Math.ceil(total.value / PAGE_SIZE)))
const editing = computed(() => form.id !== null)

// ---------------- AI 自然语言解析（规划书 10.1 / 10.3） ----------------
//
// 解析结果只**预填表单**，不直接落库：AI 对时间与优先级的理解并不可靠，
// 让用户扫一眼再点「添加」比事后去列表里改便宜得多。
const { enabled: aiEnabled, ensureStatus } = useAI()

const nlText = ref('')
const parsing = ref(false)
const parseError = ref<string | null>(null)

async function parseNaturalLanguage(): Promise<void> {
  const text = nlText.value.trim()
  if (!text || parsing.value) return
  parsing.value = true
  parseError.value = null
  try {
    const data = await aiParseTodo(text)
    form.id = null
    form.title = data.parsed.title
    form.priority = data.parsed.priority
    form.dueLocal = data.parsed.due_at ? toLocalInput(data.parsed.due_at) : ''
    nlText.value = ''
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

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    const data = await fetchTodos({
      page: page.value,
      page_size: PAGE_SIZE,
      status: statusFilter.value ?? undefined,
      due: dueFilter.value || undefined,
    })
    todos.value = data.items
    total.value = data.total
  } catch (err) {
    error.value = err instanceof Error ? err.message : '加载失败'
  } finally {
    loading.value = false
  }
}

function setFilter(patch: Record<string, unknown>): void {
  void router.push({ path: areaPath('admin', '/todos'), query: { ...patch, page: undefined } })
}

function resetForm(): void {
  form.id = null
  form.title = ''
  form.priority = 0
  form.dueLocal = ''
}

async function submit(): Promise<void> {
  if (!form.title.trim()) return
  busy.value = true
  error.value = null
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
    await load()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '保存失败'
  } finally {
    busy.value = false
  }
}

function edit(todo: Todo): void {
  form.id = todo.id
  form.title = todo.title
  form.priority = todo.priority
  // ISO(UTC) → datetime-local 需要本地时间字符串
  form.dueLocal = todo.due_at ? toLocalInput(todo.due_at) : ''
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

async function toggleDone(todo: Todo): Promise<void> {
  busy.value = true
  try {
    const next =
      todo.status === TODO_STATUS.DONE ? TODO_STATUS.PENDING : TODO_STATUS.DONE
    await setTodoStatus(todo.id, next)
    await load()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '操作失败'
  } finally {
    busy.value = false
  }
}

async function archive(todo: Todo): Promise<void> {
  busy.value = true
  try {
    const next =
      todo.status === TODO_STATUS.ARCHIVED ? TODO_STATUS.PENDING : TODO_STATUS.ARCHIVED
    await setTodoStatus(todo.id, next)
    await load()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '操作失败'
  } finally {
    busy.value = false
  }
}

async function remove(todo: Todo): Promise<void> {
  if (!window.confirm(`删除待办「${todo.title}」？`)) return
  busy.value = true
  try {
    await deleteTodo(todo.id)
    if (form.id === todo.id) resetForm()
    await load()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '删除失败'
  } finally {
    busy.value = false
  }
}

onMounted(() => {
  setPageMeta({ title: '待办' })
  // 拉一次 AI 开关：未启用时整个自然语言入口不渲染
  void ensureStatus()
  void load()
})

watch(() => route.query, load)
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <h1 class="title">待办</h1>

    <!-- 自然语言解析（仅 AI 启用时出现） -->
    <form v-if="aiEnabled" class="nl" @submit.prevent="parseNaturalLanguage">
      <input
        v-model="nlText"
        class="nl__input"
        type="text"
        maxlength="500"
        placeholder="用一句话描述，如「明天下午三点前交周报，高优先级」"
      />
      <button class="button" type="submit" :disabled="parsing || !nlText.trim()">
        {{ parsing ? '解析中…' : 'AI 解析' }}
      </button>
      <span class="nl__hint">解析后填入下方表单，确认无误再添加</span>
    </form>
    <p v-if="parseError" class="hint hint--error">{{ parseError }}</p>

    <!-- 新建 / 编辑 -->
    <form class="composer" @submit.prevent="submit">
      <input
        v-model="form.title"
        class="composer__title"
        type="text"
        maxlength="255"
        placeholder="要做点什么？"
      />
      <select v-model.number="form.priority" class="composer__field">
        <option :value="0">优先级：无</option>
        <option :value="1">优先级：低</option>
        <option :value="2">优先级：中</option>
        <option :value="3">优先级：高</option>
      </select>
      <input v-model="form.dueLocal" class="composer__field" type="datetime-local" />
      <button class="button button--primary" type="submit" :disabled="busy || !form.title.trim()">
        {{ editing ? '保存' : '添加' }}
      </button>
      <button v-if="editing" class="button" type="button" @click="resetForm">取消</button>
    </form>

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
    </div>

    <p v-if="error" class="hint hint--error">{{ error }}</p>
    <p v-if="loading" class="hint">加载中…</p>
    <p v-else-if="!todos.length" class="hint">没有符合条件的待办。</p>

    <ul v-else class="list">
      <li
        v-for="todo in todos"
        :key="todo.id"
        class="item"
        :class="{ 'item--done': todo.status === TODO_STATUS.DONE }"
      >
        <input
          class="item__check"
          type="checkbox"
          :checked="todo.status === TODO_STATUS.DONE"
          :disabled="busy"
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
        <div class="item__actions">
          <button class="link" type="button" :disabled="busy" @click="edit(todo)">编辑</button>
          <button class="link" type="button" :disabled="busy" @click="archive(todo)">
            {{ todo.status === TODO_STATUS.ARCHIVED ? '取消归档' : '归档' }}
          </button>
          <button class="link link--danger" type="button" :disabled="busy" @click="remove(todo)">
            删除
          </button>
        </div>
      </li>
    </ul>

    <nav v-if="totalPages > 1" class="pager">
      <button
        class="pager__button"
        type="button"
        :disabled="page <= 1"
        @click="router.push({ query: { ...route.query, page: page - 1 } })"
      >
        上一页
      </button>
      <span class="pager__info">{{ page }} / {{ totalPages }}</span>
      <button
        class="pager__button"
        type="button"
        :disabled="page >= totalPages"
        @click="router.push({ query: { ...route.query, page: page + 1 } })"
      >
        下一页
      </button>
    </nav>
  </ContentPage>
</template>

<style scoped>
.title {
  margin: 0 0 1.25rem;
  font-size: 1.5rem;
  font-weight: 600;
}

.nl {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  margin-bottom: 0.75rem;
  padding: 0.6rem 0.75rem;
  border: 1px solid rgba(122, 162, 247, 0.35);
  border-radius: 0.5rem;
}

.nl__input {
  flex: 1;
  min-width: 14rem;
  padding: 0.45rem 0.7rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: rgba(255, 255, 255, 0.03);
  color: var(--color-text);
  font-size: 0.875rem;
}

.nl__input:focus {
  outline: none;
  border-color: var(--color-accent);
}

.nl__hint {
  font-size: 0.6875rem;
  color: var(--color-text-muted);
}

.composer {
  display: flex;
  flex-wrap: wrap;
  gap: 0.6rem;
  margin-bottom: 1.25rem;
}

.composer__title {
  flex: 1;
  min-width: 12rem;
  padding: 0.45rem 0.7rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: rgba(255, 255, 255, 0.03);
  color: var(--color-text);
  font-size: 0.875rem;
}

.composer__field {
  padding: 0.45rem 0.6rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: rgba(255, 255, 255, 0.03);
  color: var(--color-text);
  font-size: 0.8125rem;
}

.composer__title:focus,
.composer__field:focus {
  outline: none;
  border-color: var(--color-accent);
}

.filters {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.5rem;
  margin-bottom: 1.25rem;
}

.filters__gap {
  flex: 1;
}

.chip {
  padding: 0.28rem 0.75rem;
  border: 1px solid var(--color-border);
  border-radius: 999px;
  background: transparent;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
  cursor: pointer;
}

.chip.is-active {
  border-color: var(--color-accent);
  color: var(--color-accent);
}

.chip--danger.is-active {
  border-color: #f7768e;
  color: #f7768e;
}

.hint {
  color: var(--color-text-muted);
}

.hint--error {
  color: #f7768e;
}

.list {
  margin: 0;
  padding: 0;
  list-style: none;
}

.item {
  display: flex;
  align-items: flex-start;
  gap: 0.75rem;
  padding: 0.7rem 0;
  border-bottom: 1px solid rgba(255, 255, 255, 0.06);
}

.item--done .item__title {
  color: var(--color-text-muted);
  text-decoration: line-through;
}

.item__check {
  margin-top: 0.2rem;
}

.item__main {
  flex: 1;
  min-width: 0;
}

.item__title {
  display: block;
  font-size: 0.9375rem;
  word-break: break-word;
}

.item__meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  margin-top: 0.25rem;
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.is-overdue {
  color: #f7768e;
}

.priority {
  padding: 0.05rem 0.45rem;
  border: 1px solid var(--color-border);
  border-radius: 999px;
}

.priority--3 {
  border-color: rgba(247, 118, 142, 0.6);
  color: #f7768e;
}

.priority--2 {
  border-color: rgba(224, 175, 104, 0.6);
  color: #e0af68;
}

.item__actions {
  display: flex;
  flex-wrap: wrap;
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

.button:disabled {
  opacity: 0.45;
  cursor: not-allowed;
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
