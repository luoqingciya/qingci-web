<script setup lang="ts">
/**
 * 考试列表（规划书 11.3 / 11.9）：按分组浏览、创建、发布/结束、归档与回收站。
 *
 * 删除分两级，界面上也刻意分开：
 * - 「删除」= 移入回收站（可还原），有待评判答卷时后端要求二次确认（33007）；
 * - 「彻底删除」= 物理删除且不可逆，必须先看清将删掉多少数据、再逐字输入考试标题。
 */
import { computed, nextTick, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'

import { ApiError } from '../../api/client'
import {
  createExam,
  deleteExam,
  fetchExams,
  fetchPurgePreview,
  purgeExam,
  restoreExam,
  setExamArchived,
  updateExam,
} from '../../api/exam'
import { EXAM_MODE, EXAM_STATUS, type Exam, type PurgePreview } from '../../api/types'
import AdminNav from '../../components/AdminNav.vue'
import Pagination from '../../components/Pagination.vue'
import ContentPage from '../../components/ContentPage.vue'
import PageState from '../../components/PageState.vue'
import SelectField from '../../components/SelectField.vue'
import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
import { formatDateTime } from '../../utils/format'
import { areaPath, areaUrl } from '../../utils/nav'
import { useToast } from '../../composables/useToast'

const PAGE_SIZE = 20
const toast = useToast()

const GROUPS = [
  { key: 'default', label: '进行中 / 未发布' },
  { key: 'archived', label: '已归档' },
  { key: 'trash', label: '回收站' },
] as const

/** 自定义下拉的选项。 */
const MODE_OPTIONS = [
  { value: EXAM_MODE.PRACTICE, label: '刷题模式', hint: '凭链接练习' },
  { value: EXAM_MODE.EXAM, label: '考试模式', hint: '限时 + 名单' },
]

type GroupKey = (typeof GROUPS)[number]['key']

const route = useRoute()
const router = useRouter()

const dialog = useDialog()

const exams = ref<Exam[]>([])
const total = ref(0)

/**
 * 归档 / 还原会跨分组（进行中 ↔ 已归档），乐观移除后若 API 失败要能插回原位。
 * 记下移除时的下标，恢复时 splice 回去——顺序不保证与服务器一致，但足够近似。
 */
function removeLocally(exam: Exam): number {
  const index = exams.value.findIndex((item) => item.id === exam.id)
  if (index !== -1) exams.value.splice(index, 1)
  total.value = Math.max(0, total.value - 1)
  return index
}

function restoreLocally(exam: Exam, index: number): void {
  exams.value.splice(Math.min(index, exams.value.length), 0, exam)
  total.value += 1
}
const loading = ref(true)
const busy = ref(false)
const error = ref<string | null>(null)
const copiedToken = ref<string | null>(null)

const form = reactive({ title: '', mode: EXAM_MODE.PRACTICE, token: '' })

const group = computed<GroupKey>(() => {
  const raw = route.query.group
  return raw === 'archived' || raw === 'trash' ? raw : 'default'
})
const page = computed(() => Number(route.query.page ?? 1) || 1)
const totalPages = computed(() => Math.max(1, Math.ceil(total.value / PAGE_SIZE)))

function shareLink(exam: Exam): string {
  return areaUrl('exam', `/${exam.token}`)
}

function statusLabel(exam: Exam): string {
  if (exam.status === EXAM_STATUS.RUNNING) return '进行中'
  if (exam.status === EXAM_STATUS.FINISHED) return '已结束'
  return '未发布'
}

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    const data = await fetchExams({ group: group.value, page: page.value, page_size: PAGE_SIZE })
    exams.value = data.items
    total.value = data.total
  } catch (err) {
    error.value = err instanceof Error ? err.message : '加载失败'
  } finally {
    loading.value = false
  }
}

function setGroup(next: GroupKey): void {
  void router.push({ path: areaPath('admin', '/exams'), query: { group: next } })
}

async function submit(): Promise<void> {
  if (!form.title.trim()) return
  busy.value = true
  error.value = null
  try {
    const created = await createExam({
      title: form.title.trim(),
      mode: form.mode,
      token: form.token.trim() || null,
    })
    form.title = ''
    form.token = ''
    await load()
    await router.push(areaPath('admin', `/exams/${created.id}`))
  } catch (err) {
    error.value = err instanceof Error ? err.message : '创建失败'
  } finally {
    busy.value = false
  }
}

async function toggleStatus(exam: Exam): Promise<void> {
  const next =
    exam.status === EXAM_STATUS.RUNNING ? EXAM_STATUS.FINISHED : EXAM_STATUS.RUNNING
  // 状态翻转不跨分组，原地替换即可
  const index = exams.value.findIndex((item) => item.id === exam.id)
  if (index !== -1) exams.value.splice(index, 1, { ...exam, status: next })
  try {
    await updateExam(exam.id, { status: next })
    toast.success(next === EXAM_STATUS.RUNNING ? '已开放' : '已结束')
  } catch (err) {
    if (index !== -1) exams.value.splice(index, 1, exam)
    error.value = err instanceof Error ? err.message : '操作失败'
  }
}

async function archive(exam: Exam): Promise<void> {
  const index = removeLocally(exam)
  try {
    await setExamArchived(exam.id, !exam.archived)
  } catch (err) {
    // 进行中的考试禁止归档，后端会给出明确提示；恢复视图
    if (index !== -1) restoreLocally(exam, index)
    error.value = err instanceof Error ? err.message : '操作失败'
  }
}

async function remove(exam: Exam): Promise<void> {
  if (
      !(await dialog.confirm({
        title: `把《${exam.title}》移入回收站？`,
        message: '之后可在回收站还原。',
        confirmText: '移入回收站',
      }))
    )
      return
  const index = removeLocally(exam)
  try {
    await deleteExam(exam.id)
    toast.success('已移入回收站')
  } catch (err) {
    // 33007：还有待评判的答卷，删掉就得先还原才能继续评卷，必须显式确认
    if (err instanceof ApiError && err.code === 33007) {
      if (
        !(await dialog.confirm({
          title: '仍要移入回收站吗？',
          message: err.message,
          tone: 'warn',
          confirmText: '继续',
        }))
      ) {
        if (index !== -1) restoreLocally(exam, index)
        return
      }
      try {
        const data = await deleteExam(exam.id, true)
        toast.success(`已移入回收站（含 ${data.pending_reviews} 份待评判答卷）`)
      } catch (retryErr) {
        if (index !== -1) restoreLocally(exam, index)
        error.value = retryErr instanceof Error ? retryErr.message : '删除失败'
      }
      return
    }
    if (index !== -1) restoreLocally(exam, index)
    error.value = err instanceof Error ? err.message : '删除失败'
  }
}

// ---------------- 彻底删除（规划书 11.9，不可逆） ----------------

const purgeTarget = ref<Exam | null>(null)
const purgePreview = ref<PurgePreview | null>(null)
const purgeTitle = ref('')
const purgeLoading = ref(false)

const purgeReady = computed(
  () => Boolean(purgePreview.value) && purgeTitle.value.trim() === purgePreview.value?.title,
)

async function openPurge(exam: Exam): Promise<void> {
  purgeTarget.value = exam
  purgePreview.value = null
  purgeTitle.value = ''
  purgeLoading.value = true
  error.value = null
  try {
    purgePreview.value = await fetchPurgePreview(exam.id)
    // 预览加载完、输入框挂载后再聚焦
    await nextTick()
    document.querySelector<HTMLInputElement>('.dialog__input')?.focus()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '无法获取删除预览'
    purgeTarget.value = null
  } finally {
    purgeLoading.value = false
  }
}

/** 打开前聚焦的元素，关闭时归还（键盘用户关掉弹窗后不该掉到 <body>）。 */
let purgeRestoreFocus: HTMLElement | null = null

function closePurge(): void {
  purgeTarget.value = null
  purgePreview.value = null
  purgeTitle.value = ''
  purgeRestoreFocus?.focus()
  purgeRestoreFocus = null
}

/** Esc 关闭。挂在 window 上而不是弹窗 div 上：焦点可能还在弹窗里的输入框。 */
function onPurgeKeydown(event: KeyboardEvent): void {
  if (!purgeTarget.value || event.key !== 'Escape') return
  event.preventDefault()
  closePurge()
}

watch(purgeTarget, (target) => {
  if (target) {
    const active = document.activeElement
    purgeRestoreFocus = active instanceof HTMLElement ? active : null
  }
})

onUnmounted(() => {
  window.removeEventListener('keydown', onPurgeKeydown)
})

onMounted(() => {
  window.addEventListener('keydown', onPurgeKeydown)
})

async function confirmPurge(): Promise<void> {
  const exam = purgeTarget.value
  if (!exam || !purgeReady.value) return
  busy.value = true
  error.value = null
  try {
    const data = await purgeExam(exam.id, purgeTitle.value.trim())
    toast.success(`已彻底删除《${data.title}》，同时清理 ${data.removed_files} 个抓拍文件`)
    closePurge()
    // 不可逆操作不提供撤销，本地移除即可——不重新拉列表
    removeLocally(exam)
  } catch (err) {
    error.value = err instanceof Error ? err.message : '彻底删除失败'
  } finally {
    busy.value = false
  }
}

async function restore(exam: Exam): Promise<void> {
  const index = removeLocally(exam)
  try {
    await restoreExam(exam.id)
  } catch (err) {
    if (index !== -1) restoreLocally(exam, index)
    error.value = err instanceof Error ? err.message : '还原失败'
  }
}

async function copyShare(exam: Exam): Promise<void> {
  try {
    await navigator.clipboard.writeText(shareLink(exam))
    copiedToken.value = exam.token
    window.setTimeout(() => (copiedToken.value = null), 1500)
  } catch {
    error.value = '复制失败，请手动复制'
  }
}

onMounted(() => {
  setPageMeta({ title: '考试' })
  void load()
})

watch(() => route.query, load)
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <h1 class="title">考试</h1>

    <!-- 创建：收进一张卡片。
         改版前四个控件直接铺在页面顶部，与下方列表没有任何分界，
         看起来像「一排筛选器」而不是「新建表单」。 -->
    <section class="composer">
      <h2 class="composer__title">新建考试</h2>
      <form class="composer__form" @submit.prevent="submit">
        <input
          v-model="form.title"
          class="input composer__name"
          type="text"
          maxlength="255"
          placeholder="考试名称，如「Python 基础练习」"
        />
        <SelectField v-model.number="form.mode" class="composer__mode" :options="MODE_OPTIONS" />
        <input
          v-model="form.token"
          class="input composer__token"
          type="text"
          maxlength="32"
          placeholder="自定义 token（留空随机）"
        />
        <button class="button button--primary" type="submit" :disabled="busy || !form.title.trim()">
          创建
        </button>
      </form>
    </section>

    <div class="filters">
      <button
        v-for="item in GROUPS"
        :key="item.key"
        class="chip"
        :class="{ 'is-active': group === item.key }"
        type="button"
        @click="setGroup(item.key)"
      >
        {{ item.label }}
      </button>
    </div>

    <p v-if="error && exams.length" class="hint hint--error">{{ error }}</p>
    <PageState v-if="loading" kind="loading" title="正在加载考试列表" />
    <PageState
      v-else-if="error"
      kind="error"
      title="考试列表加载失败"
      :description="error"
      action-label="重试"
      @action="load"
    />
    <PageState
      v-else-if="!exams.length"
      kind="empty"
      title="这个分组下还没有内容"
      description="可以在上方新建考试，或切换其他状态分组。"
    />

    <ul v-else class="list">
      <li v-for="exam in exams" :key="exam.id" class="item">
        <div class="item__main">
          <div class="item__head">
            <RouterLink class="item__title" :to="areaPath('admin', `/exams/${exam.id}`)">
              {{ exam.title }}
            </RouterLink>
            <span class="badge" :class="`badge--${exam.mode}`">
              {{ exam.mode === EXAM_MODE.PRACTICE ? '刷题' : '考试' }}
            </span>
            <span class="badge" :class="{ 'badge--on': exam.status === EXAM_STATUS.RUNNING }">
              {{ statusLabel(exam) }}
            </span>
          </div>
          <p class="item__meta">
            <span>{{ exam.question_count ?? 0 }} 题</span>
            <span class="item__sep" aria-hidden="true">·</span>
            <code class="item__token">{{ exam.token }}</code>
            <span class="item__sep" aria-hidden="true">·</span>
            <span>{{ formatDateTime(exam.created_at) }}</span>
          </p>
        </div>

        <!-- 操作分三档：主操作（打开）、日常操作、危险操作。
             改版前五个链接等距排成一串，删除与「复制链接」看起来同等重要。 -->
        <div class="item__actions">
          <a
            v-if="exam.status === EXAM_STATUS.RUNNING"
            class="link link--strong"
            :href="shareLink(exam)"
            target="_blank"
            rel="noopener noreferrer"
          >
            打开
          </a>
          <button class="link" type="button" :disabled="busy" @click="copyShare(exam)">
            {{ copiedToken === exam.token ? '已复制' : '复制链接' }}
          </button>
          <button class="link" type="button" :disabled="busy" @click="toggleStatus(exam)">
            {{ exam.status === EXAM_STATUS.RUNNING ? '结束' : '开放' }}
          </button>
          <button
            v-if="group !== 'trash'"
            class="link"
            type="button"
            :disabled="busy"
            @click="archive(exam)"
          >
            {{ exam.archived ? '取消归档' : '归档' }}
          </button>
          <button v-if="group === 'trash'" class="link" type="button" :disabled="busy" @click="restore(exam)">
            还原
          </button>
          <span class="item__divider" aria-hidden="true"></span>
          <button
            v-if="group === 'trash'"
            class="link link--danger"
            type="button"
            :disabled="busy"
            @click="openPurge(exam)"
          >
            彻底删除
          </button>
          <button
            v-else
            class="link link--danger"
            type="button"
            :disabled="busy"
            @click="remove(exam)"
          >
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

    <!-- 彻底删除确认：不可逆操作，先摆出代价，再要求逐字输入标题 -->
    <Teleport to="body">
      <div v-if="purgeTarget" class="overlay" @click.self="closePurge">
        <div
          class="dialog"
          role="dialog"
          aria-modal="true"
          aria-labelledby="purge-dialog-title"
          aria-describedby="purge-dialog-warning"
        >
          <h2 id="purge-dialog-title" class="dialog__title">
            彻底删除《{{ purgeTarget.title }}》
          </h2>

        <p id="purge-dialog-warning" class="dialog__warning">
          此操作<strong>不可逆</strong>：数据库记录与磁盘上的抓拍文件都会被物理删除，
          无法通过回收站还原。
        </p>

        <p v-if="purgeLoading" class="hint">正在统计将删除的数据…</p>
        <template v-else-if="purgePreview">
          <ul class="dialog__stats">
            <li><span>考生名单</span>{{ purgePreview.participants }} 人</li>
            <li><span>答卷</span>{{ purgePreview.submissions }} 份</li>
            <li><span>作答记录</span>{{ purgePreview.answers }} 条</li>
            <li><span>题目</span>{{ purgePreview.questions }} 道</li>
            <li><span>监考事件</span>{{ purgePreview.proctor_events }} 条</li>
            <li>
              <span>抓拍文件</span>
              {{ purgePreview.snapshot_files }} 个（记录 {{ purgePreview.proctor_snapshots }} 条）
            </li>
          </ul>

          <p class="dialog__ask">
            请输入考试标题 <code>{{ purgePreview.title }}</code> 以确认：
          </p>
          <input
            v-model="purgeTitle"
            class="dialog__input"
            type="text"
            :placeholder="purgePreview.title"
            autocomplete="off"
          />
        </template>

          <div class="dialog__actions">
            <button class="button" type="button" @click="closePurge">取消</button>
            <button
              class="button button--danger"
              type="button"
              :disabled="!purgeReady || busy"
              @click="confirmPurge"
            >
              {{ busy ? '删除中…' : '确认彻底删除' }}
            </button>
          </div>
        </div>
      </div>
    </Teleport>
  </ContentPage>
</template>

<style scoped>
/* ---------- 创建区 ---------- */
.composer {
  margin-bottom: 1.25rem;
  padding: 1.1rem 1.25rem 1.25rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius);
  background: var(--color-surface);
  box-shadow: var(--shadow-card);
}

.composer__title {
  margin: 0 0 0.85rem;
  font-size: var(--text-base);
  font-weight: 600;
}

/* 用 flex + 各自的基础宽度，而不是固定网格列：
   名称框吃掉剩余宽度，模式与 token 保持自然宽度，窄屏时整块换行。
   固定 4 列在 768–1024px 之间会把名称框压到 12rem 以下。 */
.composer__form {
  display: flex;
  flex-wrap: wrap;
  gap: 0.6rem;
}

.composer__name {
  flex: 1 1 16rem;
  min-width: 0;
}

/* SelectField 是自带完整视觉的原子控件，调用方只约束布局，
   不要再加 border / padding / background，否则会形成同心双框。 */
.composer__mode {
  flex: 0 0 9.5rem;
}

/* 用 `0 0`（不放大也不收缩）而不是 `0 1`：允许收缩时，名称框会把
   token 框压到 9rem 以下，placeholder「自定义 token（留空随机）」被截成
   「自定义 token（留空随…」。放不下就让整行换行。 */
.composer__token {
  flex: 0 0 12rem;
}

/* ---------- 分组筛选 ---------- */
.filters {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
  margin-bottom: 1.25rem;
}

.chip {
  padding: 0.28rem 0.75rem;
  font-size: var(--text-sm);
}

/* ---------- 列表 ---------- */
.list {
  display: flex;
  flex-direction: column;
  gap: 0.6rem;
  margin: 0;
  padding: 0;
  list-style: none;
}

/* 每条考试是一张卡，不是一个「带下划线的行」。
   改版前所有考试共享一条连续的分隔线，标题与操作挤在同一行，
   条目多了之后很难判断「哪几个链接属于哪一场考试」。 */
.item {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem 1.5rem;
  padding: 0.9rem 1.1rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius);
  background: var(--color-surface);
  transition: border-color 0.16s ease;
}

.item:hover {
  border-color: var(--color-border-strong);
}

.item__main {
  flex: 1 1 20rem;
  min-width: 0;
}

.item__head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.5rem;
}

.item__title {
  font-size: var(--text-base);
  font-weight: 600;
  color: var(--color-text);
  transition: color 0.16s ease;
}

.item__title:hover {
  color: var(--color-accent);
}

.item__meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.45rem;
  margin: 0.4rem 0 0;
  font-size: var(--text-xs);
  color: var(--color-text-dim);
  font-variant-numeric: tabular-nums;
}

/* token 是会被复制、会出现在链接里的「机器值」，用等宽字 + 凹槽底
   与周围的中文说明区分开；混在普通文字里时很容易看错字符。 */
.item__token {
  padding: 0.05rem 0.35rem;
  border-radius: 4px;
  background: var(--color-input);
  font-family: var(--font-mono);
  font-size: 0.6875rem;
  color: var(--color-text-muted);
}

.item__sep {
  opacity: 0.45;
}

.item__actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.1rem;
  flex-shrink: 0;
}

/* 操作链接加大点击区。全局 `.link` 只有 23px 高，五个链接排在一起时
   手指几乎不可能点准（移动端尤其明显）。 */
.item__actions .link {
  padding: 0.35rem 0.5rem;
  border-radius: var(--radius-sm);
}

.item__actions .link:hover {
  background: rgba(255, 255, 255, 0.05);
}

/* 主操作「打开」用正文色，与其余次要链接拉开一档 */
.link--strong {
  color: var(--color-text);
  font-weight: 500;
}

/* 危险操作前加一条竖线，避免「删除」与「归档」看起来是同一组 */
.item__divider {
  width: 1px;
  height: 0.95rem;
  margin: 0 0.35rem;
  background: var(--color-border);
}

.badge {
  padding: 0.05rem 0.45rem;
}

.badge--2 {
  border-color: var(--color-warn-soft);
  color: var(--color-warn);
}

.overlay {
  position: fixed;
  inset: 0;
  z-index: var(--z-modal, 60);
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 1.5rem;
  background: var(--color-overlay);
}

.dialog {
  width: 100%;
  max-width: 30rem;
  padding: 1.1rem 1.25rem 1.25rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius);
  background: var(--color-surface);
}

.dialog__title {
  margin: 0 0 0.6rem;
  font-size: 1.0625rem;
  font-weight: 600;
}

.dialog__warning {
  margin: 0 0 0.9rem;
  padding: 0.5rem 0.7rem;
  border: 1px solid var(--color-danger-soft);
  border-radius: var(--radius-sm);
  font-size: 0.8125rem;
  line-height: 1.7;
  color: var(--color-danger);
}

.dialog__stats {
  margin: 0 0 0.9rem;
  padding: 0;
  list-style: none;
  font-size: 0.8125rem;
}

.dialog__stats li {
  display: flex;
  justify-content: space-between;
  padding: 0.28rem 0;
  border-bottom: 1px solid var(--color-border-soft);
}

.dialog__stats li span {
  color: var(--color-text-muted);
}

.dialog__ask {
  margin: 0 0 0.45rem;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}

.dialog__ask code {
  color: var(--color-text);
}

.dialog__input {
  width: 100%;
  padding: 0.55rem 0.7rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-input);
  color: var(--color-text);
  font-size: var(--text-base);
}

.dialog__input:focus {
  outline: none;
  border-color: var(--color-danger);
}

.dialog__actions {
  display: flex;
  justify-content: flex-end;
  gap: 0.6rem;
  margin-top: 1.1rem;
}

</style>
