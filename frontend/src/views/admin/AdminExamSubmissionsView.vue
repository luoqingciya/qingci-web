<script setup lang="ts">
/**
 * 成绩与人工评判（规划书 11.4 / 11.7）。
 *
 * 列表可切换「全部 / 待评判」；展开某份答卷后，对标记为待评判的题目逐题打分与写评语，
 * 全部评完后答卷自动置为「已完成」并重算总分。
 */
import { computed, onMounted, reactive, ref } from 'vue'
import { useRoute } from 'vue-router'

import { fetchExam, fetchPendingReviews, fetchSubmissionDetail, fetchSubmissions, scoreAnswer } from '../../api/exam'
import type { Exam, SubmissionAnswer, SubmissionDetail, SubmissionRow } from '../../api/types'
import { SUBMISSION_STATUS } from '../../api/types'
import AdminNav from '../../components/AdminNav.vue'
import ContentPage from '../../components/ContentPage.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { formatDateTime } from '../../utils/format'
import { areaPath } from '../../utils/nav'

const route = useRoute()
const examId = computed(() => Number(route.params.id))

type Filter = 'all' | 'pending'

const exam = ref<Exam | null>(null)
const rows = ref<SubmissionRow[]>([])
const loading = ref(true)
const busy = ref(false)
const error = ref<string | null>(null)
const notice = ref<string | null>(null)
const filter = ref<Filter>('all')

const detail = ref<SubmissionDetail | null>(null)
const editing = reactive<Record<number, { score: string; comment: string }>>({})

const pendingCount = computed(() => rows.value.filter((row) => row.status === SUBMISSION_STATUS.PENDING_REVIEW).length)

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    const [examDetail, list] = await Promise.all([
      fetchExam(examId.value),
      filter.value === 'pending'
        ? fetchPendingReviews(examId.value)
        : fetchSubmissions(examId.value),
    ])
    exam.value = examDetail
    rows.value = list
  } catch (err) {
    error.value = err instanceof Error ? err.message : '加载失败'
  } finally {
    loading.value = false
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
  await load()
}

onMounted(() => {
  setPageMeta({ title: '成绩与评判' })
  void load()
})
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <div class="head">
      <h1 class="title">成绩与评判{{ exam ? ` · ${exam.title}` : '' }}</h1>
      <RouterLink class="button" :to="areaPath('admin', `/exams/${examId}`)">
        返回考试
      </RouterLink>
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

.filters {
  display: flex;
  gap: 0.5rem;
  margin-bottom: 1.25rem;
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
  padding: 0.8rem 0;
  border-bottom: 1px solid rgba(255, 255, 255, 0.06);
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
  color: #e0af68;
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
  border: 1px solid var(--color-border);
  border-radius: 999px;
  font-size: 0.6875rem;
  color: var(--color-text-muted);
}

.badge--pending {
  border-color: rgba(224, 175, 104, 0.6);
  color: #e0af68;
}

.detail {
  margin-top: 0.8rem;
  padding: 0.8rem;
  border: 1px solid var(--color-border);
  border-radius: 0.5rem;
}

.answer {
  padding: 0.6rem 0;
  border-bottom: 1px solid rgba(255, 255, 255, 0.05);
}

.answer:last-child {
  border-bottom: none;
}

.answer--pending {
  background: rgba(224, 175, 104, 0.05);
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
  color: #9ece6a;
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
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: rgba(255, 255, 255, 0.03);
  color: var(--color-text);
  font-size: 0.8125rem;
}

.input--score {
  flex: 0 0 5.5rem;
  min-width: 0;
}

.input:focus {
  outline: none;
  border-color: var(--color-accent);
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
</style>
