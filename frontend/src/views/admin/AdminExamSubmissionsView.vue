<script setup lang="ts">
/**
 * 成绩与人工评判（规划书 11.4 / 11.7）。
 *
 * 列表可切换「全部 / 待评判」；展开某份答卷后，对标记为待评判的题目逐题打分与写评语，
 * 全部评完后答卷自动置为「已完成」并重算总分。
 */
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'

import {
  fetchExam,
  fetchPendingReviews,
  fetchSubmissionDetail,
  fetchSubmissions,
  scoreAnswer,
  settleExpiredSubmissions,
} from '../../api/exam'
import type { Exam, SubmissionAnswer, SubmissionDetail, SubmissionRow } from '../../api/types'
import { SUBMISSION_STATUS } from '../../api/types'
import AdminNav from '../../components/AdminNav.vue'
import ContentPage from '../../components/ContentPage.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { formatDateTime } from '../../utils/format'
import { areaPath } from '../../utils/nav'

const route = useRoute()
const router = useRouter()
const examId = computed(() => Number(route.params.id))

/** 每页条数。与后端 `DEFAULT_PAGE_SIZE` 无关，这里显式指定，翻页靠 URL query。 */
const PAGE_SIZE = 20
const page = computed(() => Number(route.query.page ?? 1) || 1)

type Filter = 'all' | 'pending'

const exam = ref<Exam | null>(null)
const rows = ref<SubmissionRow[]>([])
const loading = ref(true)
const busy = ref(false)
const settling = ref(false)
const error = ref<string | null>(null)
const notice = ref<string | null>(null)
const filter = ref<Filter>('all')

const detail = ref<SubmissionDetail | null>(null)
const editing = reactive<Record<number, { score: string; comment: string }>>({})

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

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    const [examDetail, data] = await Promise.all([
      fetchExam(examId.value),
      filter.value === 'pending'
        ? fetchPendingReviews(examId.value, { page: page.value, page_size: PAGE_SIZE })
        : fetchSubmissions(examId.value, { page: page.value, page_size: PAGE_SIZE }),
    ])
    exam.value = examDetail
    rows.value = data.items
    total.value = data.total
  } catch (err) {
    error.value = err instanceof Error ? err.message : '加载失败'
  } finally {
    loading.value = false
  }
}

/**
 * 批量结算已超时但仍显示「进行中」的答卷。
 *
 * 超时自动提交是惰性的：考生关掉页面后不再交互，答卷就永远停在「进行中」。
 * 这里给管理端一个按需收尾的入口，不必等考生再进来。
 */
async function onSettleExpired(): Promise<void> {
  settling.value = true
  error.value = null
  notice.value = null
  try {
    const result = await settleExpiredSubmissions(examId.value)
    await load()
    notice.value = result.settled
      ? `已结算 ${result.settled} 份超时答卷`
      : '没有需要结算的超时答卷'
  } catch (err) {
    error.value = err instanceof Error ? err.message : '结算失败'
  } finally {
    settling.value = false
  }
}

async function openDetail(submissionId: number): Promise<void> {
  if (detail.value?.submission_id === submissionId) {
    detail.value = null
    return
  }
  error.value = null
  try {
    const data = await fetchSubmissionDetail(submissionId)
    detail.value = data
    for (const key of Object.keys(editing)) delete editing[Number(key)]
    for (const answer of data.answers) {
      editing[answer.id] = {
        score: String(answer.score),
        comment: answer.reviewer_comment ?? '',
      }
    }
  } catch (err) {
    error.value = err instanceof Error ? err.message : '加载答卷失败'
  }
}

function needsScore(answer: SubmissionAnswer): boolean {
  return answer.needs_manual_review
}

async function saveScore(answer: SubmissionAnswer): Promise<void> {
  const draft = editing[answer.id]
  if (!draft) return
  const value = Number(draft.score)
  if (Number.isNaN(value) || value < 0) {
    error.value = '请输入有效分数'
    return
  }
  busy.value = true
  error.value = null
  notice.value = null
  try {
    await scoreAnswer(answer.id, value, draft.comment.trim() || null)
    notice.value = `第 ${answer.order_no} 题已评分`
    await load()
    if (detail.value) {
      const refreshed = await fetchSubmissionDetail(detail.value.submission_id)
      detail.value = refreshed
      for (const item of refreshed.answers) {
        editing[item.id] = {
          score: String(item.score),
          comment: item.reviewer_comment ?? '',
        }
      }
    }
  } catch (err) {
    error.value = err instanceof Error ? err.message : '评分失败'
  } finally {
    busy.value = false
  }
}

async function setFilter(next: Filter): Promise<void> {
  filter.value = next
  detail.value = null
  // 换筛选条件要回到第 1 页：否则在第 3 页切到「待评判」（可能只有 1 页）会看到空白
  if (page.value !== 1) {
    await router.push({ query: { ...route.query, page: undefined } })
    return
  }
  await load()
}

onMounted(() => {
  setPageMeta({ title: '成绩与评判' })
  void load()
})

// 翻页只改 URL query，由这里触发重新加载（与考试列表同一套做法）
watch(() => route.query, load)
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <div class="head">
      <h1 class="title">成绩与评判{{ exam ? ` · ${exam.title}` : '' }}</h1>
      <div class="head__actions">
        <button
          class="button"
          type="button"
          :disabled="settling"
          title="把已超时但仍显示「进行中」的答卷结算掉——超时自动提交是惰性的，考生不再进来就不会触发"
          @click="onSettleExpired"
        >
          {{ settling ? '结算中…' : '结算超时答卷' }}
        </button>
        <RouterLink class="button" :to="areaPath('admin', `/exams/${examId}`)">
          返回考试
        </RouterLink>
      </div>
    </div>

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

    <p v-if="error" class="hint hint--error">{{ error }}</p>
    <p v-else-if="notice" class="hint hint--ok">{{ notice }}</p>
    <p v-if="loading" class="hint">加载中…</p>
    <p v-else-if="!rows.length" class="hint">没有符合条件的答卷。</p>

    <ul v-else class="list">
      <li v-for="row in rows" :key="row.submission_id" class="item">
        <div class="item__head">
          <span class="mono">{{ row.student_no }}</span>
          <span>{{ row.name }}</span>
          <span class="badge" :class="{ 'badge--pending': row.status === SUBMISSION_STATUS.PENDING_REVIEW }">
            {{ row.status_label }}
          </span>
          <span class="item__score">{{ row.total_score }} / {{ row.max_score }}</span>
          <span v-if="row.pending_review_count" class="item__pending">
            {{ row.pending_review_count }} 题待评
          </span>
          <span class="item__time">{{ formatDateTime(row.submitted_at) }}</span>
          <RouterLink
            class="link"
            :to="areaPath('admin', `/exams/${examId}/report/${row.submission_id}`)"
            target="_blank"
            rel="noopener"
          >
            成绩报告
          </RouterLink>
          <button class="link" type="button" @click="openDetail(row.submission_id)">
            {{ detail?.submission_id === row.submission_id ? '收起' : '查看答卷' }}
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

            <div v-if="needsScore(answer)" class="scoring">
              <input
                v-model="editing[answer.id].score"
                class="input input--score"
                type="number"
                min="0"
                :max="answer.max_question_score"
                step="0.5"
              />
              <input
                v-model="editing[answer.id].comment"
                class="input"
                type="text"
                placeholder="评语（可选）"
              />
              <button
                class="button button--primary"
                type="button"
                :disabled="busy"
                @click="saveScore(answer)"
              >
                保存评分
              </button>
            </div>
            <p v-else-if="answer.reviewer_comment" class="answer__comment">
              评语：{{ answer.reviewer_comment }}
            </p>
          </div>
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
      <span class="pager__info">{{ page }} / {{ totalPages }} · 共 {{ total }} 份</span>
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
.head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 1rem;
  margin-bottom: 1.25rem;
}

/* 右侧动作区：不加这层的话，space-between 会把标题、按钮、返回链接
   三者等距摊开，按钮跑到页面中间 */
.head__actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
}

.title {
  margin: 0;
  font-size: 1.5rem;
  font-weight: 600;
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

.hint {
  color: var(--color-text-muted);
}

.hint--error {
  color: var(--color-danger);
}

.hint--ok {
  color: var(--color-ok);
}

.list {
  margin: 0;
  padding: 0;
  list-style: none;
}

.item {
  padding: 0.8rem 0;
  border-bottom: 1px solid var(--color-border-soft);
}

.item__head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  font-size: 0.875rem;
}

.item__score {
  font-variant-numeric: tabular-nums;
}

.item__pending {
  font-size: 0.75rem;
  color: var(--color-warn);
}

.item__time {
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.mono {
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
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

.answer--pending {
  background: var(--color-warn-soft);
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
  margin: 0.3rem 0 0 2.1rem;
  font-size: 0.8125rem;
  color: var(--color-ok);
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

.button {
  padding: 0.4rem 0.95rem;
  font-size: 0.8125rem;
}

.link {
  padding: 0;
  border: none;
  background: none;
  font-size: 0.8125rem;
  color: var(--color-accent);
  cursor: pointer;
}

/* 分页：与考试列表同一套外观（`.pager__button` 的视觉由全局基础组件层提供） */
.pager {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 1rem;
  margin-top: 1.5rem;
}

.pager__button {
  padding: 0.3rem 0.85rem;
  font-size: 0.8125rem;
}

.pager__info {
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}
</style>
