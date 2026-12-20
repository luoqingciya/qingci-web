<script setup lang="ts">
import PageHeader from '../../components/PageHeader.vue'
/**
 * 成绩与人工评判（规划书 11.4 / 11.7）。
 *
 * 列表可切换「全部 / 待评判」；展开某份答卷后，对标记为待评判的题目逐题打分与写评语，
 * 全部评完后答卷自动置为「已完成」并重算总分。
 */
import { computed, nextTick, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { onBeforeRouteLeave, onBeforeRouteUpdate, useRoute, useRouter } from 'vue-router'

import {
  fetchExam,
  fetchPendingReviews,
  fetchSubmissionDetail,
  fetchSubmissions,
  resetSubmissionSession,
  scoreAnswer,
  settleExpiredSubmissions,
} from '../../api/exam'
import type { Exam, SubmissionAnswer, SubmissionDetail, SubmissionRow } from '../../api/types'
import { SUBMISSION_STATUS } from '../../api/types'
import AdminNav from '../../components/AdminNav.vue'
import Pagination from '../../components/Pagination.vue'
import ContentPage from '../../components/ContentPage.vue'
import PageState from '../../components/PageState.vue'
import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
import { formatDateTime } from '../../utils/format'
import { areaPath } from '../../utils/nav'
import { useToast } from '../../composables/useToast'

const route = useRoute()
const dialog = useDialog()
const toast = useToast()
const router = useRouter()
const examId = computed(() => Number(route.params.id))

/** 每页条数。与后端 `DEFAULT_PAGE_SIZE` 无关，这里显式指定，翻页靠 URL query。 */
const PAGE_SIZE = 20
const page = computed(() => Math.max(1, Number(route.query.page ?? 1) || 1))

type Filter = 'all' | 'pending'

const exam = ref<Exam | null>(null)
const rows = ref<SubmissionRow[]>([])
const loading = ref(true)
const busy = ref(false)
const settling = ref(false)
const error = ref<string | null>(null)
const filter = computed<Filter>(() => (route.query.filter === 'pending' ? 'pending' : 'all'))

const detail = ref<SubmissionDetail | null>(null)
const loadingDetailId = ref<number | null>(null)
let detailReqId = 0
const editing = reactive<Record<number, { score: string; comment: string }>>({})
const editingAnswers = reactive<Record<number, boolean>>({})

function hasUnsavedGrading(): boolean {
  if (!detail.value) return false
  return detail.value.answers.some((ans) => {
    if (!isEditingScore(ans)) return false
    const draft = editing[ans.id]
    if (!draft) return false
    return (
      String(draft.score) !== String(ans.score) ||
      draft.comment !== (ans.reviewer_comment ?? '')
    )
  })
}

async function confirmDiscardGradingIfNeeded(): Promise<boolean> {
  if (busy.value) {
    toast.error('请等待当前操作完成')
    return false
  }
  if (!hasUnsavedGrading()) return true
  return dialog.confirm({
    title: '放弃未保存的评分或评语？',
    message: '当前答卷有尚未点击「保存评分」的修改，离开或收起后将丢失。',
    confirmText: '放弃',
    cancelText: '继续批改',
  })
}

const total = ref(0)
const totalPages = computed(() => Math.max(1, Math.ceil(total.value / PAGE_SIZE)))

/**
 * 待评判数量。
 *
 * 分页之后当页的 `rows` 代表不了全部，所以「待评判」筛选下直接用后端给的
 * `total`；「全部答卷」筛选下这个数字只覆盖当页，标签里会注明。
 */
const pendingCount = computed(() =>
  filter.value === 'pending'
    ? total.value
    : rows.value.filter((row) => row.status === SUBMISSION_STATUS.PENDING_REVIEW).length,
)

let listRequest = 0
async function load(options: { silent?: boolean } = {}): Promise<void> {
  const request = ++listRequest
  const silent = options.silent ?? false
  if (!silent && rows.value.length === 0) {
    loading.value = true
  }
  error.value = null
  try {
    const [examDetail, data] = await Promise.all([
      fetchExam(examId.value),
      filter.value === 'pending'
        ? fetchPendingReviews(examId.value, { page: page.value, page_size: PAGE_SIZE })
        : fetchSubmissions(examId.value, { page: page.value, page_size: PAGE_SIZE }),
    ])
    if (request !== listRequest) return
    exam.value = examDetail
    rows.value = data.items
    total.value = data.total
  } catch (err) {
    if (request !== listRequest) return
    const msg = err instanceof Error ? err.message : '加载失败'
    if (rows.value.length > 0) {
      toast.error(msg)
    } else {
      error.value = msg
    }
  } finally {
    if (request === listRequest) loading.value = false
  }
}

/**
 * 批量结算已超时但仍显示「进行中」的答卷。
 */
async function onSettleExpired(): Promise<void> {
  settling.value = true
  try {
    const result = await settleExpiredSubmissions(examId.value)
    await load({ silent: true })
    toast.success(
      result.settled
        ? `已结算 ${result.settled} 份超时答卷`
        : '没有需要结算的超时答卷',
    )
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '结算失败')
  } finally {
    settling.value = false
  }
}

async function onResetSession(row: SubmissionRow): Promise<void> {
  const confirmed = await dialog.confirm({
    title: `重置 ${row.name}（${row.student_no}）的设备会话？`,
    message: '重置后原设备无法继续作答或交卷，考生可在新设备上重新进入续答。',
    confirmText: '确认重置',
    tone: 'warn',
  })
  if (!confirmed) return
  busy.value = true
  try {
    await resetSubmissionSession(row.submission_id)
    toast.success(`已重置 ${row.name} 的设备会话`)
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '重置失败')
  } finally {
    busy.value = false
  }
}

async function openDetail(submissionId: number): Promise<void> {
  if (detail.value?.submission_id === submissionId) {
    if (!(await confirmDiscardGradingIfNeeded())) return
    detail.value = null
    return
  }
  if (!(await confirmDiscardGradingIfNeeded())) return

  const reqId = ++detailReqId
  loadingDetailId.value = submissionId
  try {
    const data = await fetchSubmissionDetail(submissionId)
    if (reqId !== detailReqId) return
    detail.value = data
    for (const key of Object.keys(editing)) delete editing[Number(key)]
    for (const key of Object.keys(editingAnswers)) delete editingAnswers[Number(key)]
    for (const answer of data.answers) {
      editing[answer.id] = {
        score: String(answer.score),
        comment: answer.reviewer_comment ?? '',
      }
    }
  } catch (err) {
    if (reqId !== detailReqId) return
    toast.error(err instanceof Error ? err.message : '加载答卷失败')
  } finally {
    if (reqId === detailReqId) loadingDetailId.value = null
  }
}

function needsScore(answer: SubmissionAnswer): boolean {
  return answer.needs_manual_review
}

function isEditingScore(answer: SubmissionAnswer): boolean {
  return needsScore(answer) || Boolean(editingAnswers[answer.id])
}

function startEditScore(answer: SubmissionAnswer): void {
  editing[answer.id] = {
    score: String(answer.score),
    comment: answer.reviewer_comment ?? '',
  }
  editingAnswers[answer.id] = true
}

function cancelEditScore(answer: SubmissionAnswer): void {
  editingAnswers[answer.id] = false
  editing[answer.id] = {
    score: String(answer.score),
    comment: answer.reviewer_comment ?? '',
  }
}

async function saveScore(answer: SubmissionAnswer, advance = false): Promise<void> {
  const draft = editing[answer.id]
  if (!draft || busy.value) return
  const value = Number(draft.score)
  if (!String(draft.score).trim() || !Number.isFinite(value) || !Number.isInteger(value * 2) || value < 0 || value > answer.max_question_score) {
    toast.error(`请输入 0 到 ${answer.max_question_score} 之间的有效分数`)
    return
  }
  busy.value = true
  try {
    const comment = draft.comment.trim() || null
    const summary = await scoreAnswer(answer.id, value, comment)
    toast.success(`第 ${answer.order_no} 题已评分`)

    // ⚠️ 只改本地这几处，**不要**重新拉列表或详情。
    //
    // 这里原来写的是 `await load()` + 重新 fetch 详情并整个替换 `detail.value` ——
    // 那样 Vue 会重建整个答案列表，**滚动位置立刻回到顶部**，而批改时用户正逐题往下
    // 走，每保存一题就被弹回开头，非常难受。接口已经返回了最新汇总，够用了。
    answer.score = value
    answer.reviewer_comment = comment
    answer.needs_manual_review = false
    editingAnswers[answer.id] = false

    // 外层列表那一行的统计顺手更新，同样不重建列表
    const row = rows.value.find((item) => item.submission_id === summary.submission_id)
    const prevStatus = row?.status
    if (row) Object.assign(row, summary)
    if (
      filter.value === 'pending' &&
      prevStatus === SUBMISSION_STATUS.PENDING_REVIEW &&
      summary.status !== SUBMISSION_STATUS.PENDING_REVIEW
    ) {
      total.value = Math.max(0, total.value - 1)
    }
    if (advance && detail.value) {
      const answers = detail.value.answers
      const pos = answers.indexOf(answer)
      const target = answers.slice(pos + 1).find(needsScore) ?? answers.find(needsScore)
      if (target) {
        busy.value = false
        await nextTick()
        const field = document.getElementById('score-' + target.id) as HTMLInputElement | null
        field?.focus()
        field?.select()
      } else toast.success('这份答卷已全部评完')
    }
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '评分失败')
  } finally {
    busy.value = false
  }
}

function setFilter(next: Filter): void {
  const queryFilter = next === 'pending' ? 'pending' : undefined
  if (filter.value === next && page.value === 1) return
  // 换筛选条件写入 URL query 并回到第 1 页：刷新后可保留筛选，切回时不会落在空白页
  void router.push({ query: { ...route.query, filter: queryFilter, page: undefined } })
}

function goToPage(nextPage: number): void {
  void router.push({ query: { ...route.query, page: nextPage } })
}

function beforeUnload(event: BeforeUnloadEvent): void {
  if (!hasUnsavedGrading()) return
  event.preventDefault()
  event.returnValue = ''
}

onMounted(() => {
  setPageMeta({ title: '成绩与评判' })
  window.addEventListener('beforeunload', beforeUnload)
  void load()
})

onUnmounted(() => {
  window.removeEventListener('beforeunload', beforeUnload)
})

onBeforeRouteLeave(confirmDiscardGradingIfNeeded)
onBeforeRouteUpdate(confirmDiscardGradingIfNeeded)

// 筛选与翻页只改 URL query，由这里触发重新加载（与考试列表同一套做法）
watch(() => [route.query, examId.value], () => {
  detailReqId++
  loadingDetailId.value = null
  detail.value = null
  void load()
})
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <PageHeader :title="exam ? `成绩与评判 · ${exam.title}` : '成绩与评判'">
      <div class="head__actions">
        <button
          class="button button--sm"
          type="button"
          :disabled="settling"
          title="把已超时但仍显示「进行中」的答卷结算掉——超时自动提交是惰性的，考生不再进来就不会触发"
          @click="onSettleExpired"
        >
          {{ settling ? '结算中…' : '结算超时答卷' }}
        </button>
        <RouterLink class="button button--sm" :to="areaPath('admin', `/exams/${examId}`)">
          返回考试
        </RouterLink>
      </div>
    </PageHeader>

    <div class="filters">
      <button
        class="chip"
        :class="{ 'is-active': filter === 'all' }"
        type="button"
        @click="setFilter('all')"
      >
        全部答卷
      </button>
      <button
        class="chip"
        :class="{ 'is-active': filter === 'pending' }"
        type="button"
        @click="setFilter('pending')"
      >
        待评判{{ pendingCount ? `（${pendingCount}）` : '' }}
      </button>
    </div>

    <PageState v-if="loading" kind="loading" title="正在加载答卷" />
    <PageState
      v-else-if="error"
      kind="error"
      title="答卷加载失败"
      :description="error"
      action-label="重试"
      @action="load"
    />
    <PageState
      v-else-if="!rows.length"
      kind="empty"
      :title="filter === 'pending' ? '没有待评判的答卷' : '还没有考生交卷'"
      :description="filter === 'pending' ? '全部答卷的主观题均已完成评分。' : '答卷提交后会显示在这里。'"
      :action-label="filter === 'pending' ? '查看全部答卷' : undefined"
      @action="setFilter('all')"
    />

    <ul v-else class="list">
      <li v-for="row in rows" :key="row.submission_id" class="item">
        <!-- 两行结构：第一行「谁 + 什么状态」，第二行「多少分 + 何时交」。
             改版前姓名、学号、状态、分数、待评数、时间、两个操作全挤在一行，
             七段信息视觉权重相同，扫一眼读不出谁还没评。 -->
        <div class="item__main">
          <div class="item__head">
            <span class="item__name">{{ row.name }}</span>
            <span class="item__no">{{ row.student_no }}</span>
            <span class="badge" :class="{ 'badge--pending': row.status === SUBMISSION_STATUS.PENDING_REVIEW }">
              {{ row.status_label }}
            </span>
          </div>
          <p class="item__meta">
            <span class="item__score">
              {{ row.total_score }}<span class="item__of"> / {{ row.max_score }}</span>
            </span>
            <span v-if="row.pending_review_count" class="item__pending">
              {{ row.pending_review_count }} 题待评
            </span>
            <span class="item__time">{{ formatDateTime(row.submitted_at) }}</span>
          </p>
        </div>
        <div class="item__actions">
          <button
            v-if="row.status === SUBMISSION_STATUS.IN_PROGRESS"
            class="link"
            type="button"
            :disabled="busy"
            @click="onResetSession(row)"
          >
            重置会话
          </button>
          <RouterLink
            class="link"
            :to="areaPath('admin', `/exams/${examId}/report/${row.submission_id}`)"
            target="_blank"
            rel="noopener"
          >
            成绩报告
          </RouterLink>
          <button
            class="link"
            type="button"
            :disabled="busy || loadingDetailId === row.submission_id"
            @click="openDetail(row.submission_id)"
          >
            {{
              loadingDetailId === row.submission_id
                ? '加载中…'
                : detail?.submission_id === row.submission_id
                  ? '收起'
                  : '查看答卷'
            }}
          </button>
        </div>

        <div v-if="detail?.submission_id === row.submission_id" class="detail">
          <div
            v-for="answer in detail.answers"
            :key="answer.id"
            class="answer"
            :class="{ 'answer--pending': needsScore(answer) }"
          >
            <p class="answer__head">
              <span class="answer__no">{{ answer.order_no }}</span>
              <span class="badge">{{ answer.type_label }}</span>
              <span class="answer__stem">{{ answer.stem }}</span>
              <span class="answer__score">
                {{ answer.score }} / {{ answer.max_question_score }}
              </span>
            </p>
            <p class="answer__row">
              <span class="answer__label">考生作答</span>
              <span class="answer__value">{{ answer.user_answer || '（未作答）' }}</span>
            </p>
            <p class="answer__row">
              <span class="answer__label">参考答案</span>
              <span class="answer__value">{{ answer.reference_answer || '（无）' }}</span>
            </p>

            <form v-if="isEditingScore(answer)" class="scoring"
              @keydown.ctrl.enter.prevent="saveScore(answer, true)"
              @keydown.meta.enter.prevent="saveScore(answer, true)"
              @submit.prevent="saveScore(answer, ($event.submitter as HTMLButtonElement | null)?.value === 'next')">
              <input
                :id="'score-' + answer.id" required :disabled="busy"
                v-model="editing[answer.id].score"
                class="input input--score"
                type="number"
                min="0"
                :max="answer.max_question_score"
                step="0.5"
                :aria-label="`第 ${answer.order_no} 题得分`"
              />
              <input
                :disabled="busy"
                v-model="editing[answer.id].comment"
                class="input"
                type="text"
                placeholder="评语（可选）"
                :aria-label="`第 ${answer.order_no} 题评语`"
              />
              <button
                class="button button--sm button--primary"
                type="submit"
                :disabled="busy"
              >
                {{ busy ? '保存中…' : '保存评分' }}
              </button>
              <button type="button" class="button button--sm" :disabled="busy" @click="editing[answer.id].score = '0'">零分</button>
              <button type="button" class="button button--sm" :disabled="busy" @click="editing[answer.id].score = String(answer.max_question_score)">满分</button>
              <button class="button button--sm" type="submit" value="next" title="Ctrl / ⌘ + Enter" :disabled="busy">保存并评下一题</button>
              <button
                v-if="!needsScore(answer)"
                class="button button--sm"
                type="button"
                :disabled="busy"
                @click="cancelEditScore(answer)"
              >
                取消
              </button>
            </form>
            <div v-else class="answer__reviewed">
              <p v-if="answer.reviewer_comment" class="answer__comment">
                评语：{{ answer.reviewer_comment }}
              </p>
              <button
                v-if="row.status !== SUBMISSION_STATUS.IN_PROGRESS"
                class="link answer__edit"
                type="button"
                :disabled="busy"
                @click="startEditScore(answer)"
              >
                修改评分
              </button>
            </div>
          </div>
        </div>
      </li>
    </ul>

    <Pagination
      :page="page"
      :total-pages="totalPages"
      @change="goToPage"
      :info="`共 ${total} 份`"
    />
  </ContentPage>
</template>

<style scoped>
/* 右侧动作区：不加这层的话，space-between 会把标题、按钮、返回链接
   三者等距摊开，按钮跑到页面中间 */
.head__actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
}

.filters {
  display: flex;
  gap: 0.5rem;
  margin-bottom: 1.25rem;
}

.chip {
  padding: 0.28rem 0.75rem;
  font-size: 0.8125rem;
}

.list {
  margin: 0;
  padding: 0;
  list-style: none;
}

.item {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem 1.5rem;
  padding: 0.85rem 0.6rem;
  border-bottom: 1px solid var(--color-border-soft);
  border-radius: var(--radius-sm);
  transition: background 0.16s ease;
}

.item:last-child {
  border-bottom: none;
}

.item:hover {
  background: rgba(255, 255, 255, 0.025);
}

.item__main {
  flex: 1 1 22rem;
  min-width: 0;
}

.item__head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.55rem;
  font-size: var(--text-base);
}

.item__name {
  font-weight: 600;
}

.item__no {
  font-family: var(--font-mono);
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}

.item__meta {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 0.75rem;
  margin: 0.35rem 0 0;
  font-size: var(--text-xs);
  color: var(--color-text-dim);
  font-variant-numeric: tabular-nums;
}

/* 分数是这一行的核心数据：给到 1.125rem 并与说明文字拉开一档 */
.item__score {
  font-size: var(--text-lg);
  font-weight: 600;
  color: var(--color-text);
}

.item__of {
  font-size: var(--text-xs);
  font-weight: 400;
  color: var(--color-text-dim);
}

.item__pending {
  color: var(--color-warn);
}

.item__time {
  color: var(--color-text-dim);
}

.item__actions {
  display: flex;
  align-items: center;
  gap: 0.15rem;
  flex-shrink: 0;
}

.badge {
  padding: 0.05rem 0.45rem;
  font-size: 0.6875rem;
}

.badge--pending {
  border-color: var(--color-warn-soft);
  color: var(--color-warn);
}

.detail {
  flex: 0 0 100%;
  width: 100%;
  margin-top: 0.8rem;
  padding: 0.8rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius);
}

.answer {
  padding: 0.6rem 0;
  border-bottom: 1px solid var(--color-border-soft);
}

.answer:last-child {
  border-bottom: none;
}

/* 待评分的题用极淡的暖黄底标出。
   原先用的是 `--color-warn-soft`（0.42 不透明度的黄），会把整块铺成亮黄，
   上面的米白文字几乎读不出来。 */
.answer--pending {
  background: rgba(227, 192, 127, 0.08);
}

.answer__head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  margin: 0 0 0.4rem;
  font-size: 0.875rem;
}

.answer__no {
  width: 1.5rem;
  color: var(--color-text-muted);
}

.answer__stem {
  flex: 1;
  min-width: 10rem;
}

.answer__score {
  font-size: 0.8125rem;
  font-variant-numeric: tabular-nums;
}

.answer__row {
  display: flex;
  gap: 0.6rem;
  margin: 0 0 0.25rem 2.1rem;
  font-size: 0.8125rem;
}

.answer__label {
  flex-shrink: 0;
  color: var(--color-text-muted);
}

.answer__value {
  white-space: pre-wrap;
  word-break: break-word;
}

.answer__comment {
  margin: 0;
  font-size: 0.8125rem;
  color: var(--color-ok);
}

.answer__reviewed {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  margin: 0.3rem 0 0 2.1rem;
}

.answer__edit {
  font-size: 0.75rem;
}

.scoring {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  margin: 0.6rem 0 0 2.1rem;
}

.input {
  flex: 1;
  min-width: 10rem;
  padding: 0.4rem 0.6rem;
  font-size: 0.8125rem;
}

.input--score {
  flex: 0 0 5.5rem;
  min-width: 0;
}

/* 分页：与考试列表同一套外观（`.pager__button` 的视觉由全局基础组件层提供） */
@media (max-width: 48rem) {
  .item__actions {
    width: 100%;
    flex-wrap: wrap;
    justify-content: flex-end;
  }

  .answer__row,
  .answer__reviewed,
  .scoring {
    margin-left: 0;
  }
}
</style>
