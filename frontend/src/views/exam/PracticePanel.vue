<script setup lang="ts">
import { BookMarked, CheckCircle2, ChevronRight, CircleX, Clock3, RotateCcw } from '@lucide/vue'
import AnswerWorkspace from './AnswerWorkspace.vue'
/**
 * 刷题面板（规划书 11.1 / 11.4）。
 *
 * 由 `ExamTakeView` 在确认模式为「刷题」后渲染，考试信息通过 props 传入，
 * 因此本组件只负责取题目与判题。
 *
 * 逐题作答 → 提交后立即判定并展示标准答案与解析（刷题模式的核心价值）。
 * 题目列表接口**不下发答案**，答案只在本组件提交作答后由判题接口返回。
 */
import { computed, nextTick, onMounted, ref, watch } from 'vue'

import { checkAnswer, fetchTakeQuestions, fetchWrongBook } from '../../api/exam'
import type { WrongBookCounts } from '../../api/types'
import PageState from '../../components/PageState.vue'
import { useDialog } from '../../composables/useDialog'
import { useToast } from '../../composables/useToast'
import { areaPath } from '../../utils/nav'
import { getLearnerKey } from '../../utils/learner'
import type { ExamQuestion, JudgeResult, TakeInfo } from '../../api/types'

const props = defineProps<{ info: TakeInfo; token: string }>()

const dialog = useDialog()
const questions = ref<ExamQuestion[]>([])
const index = ref(0)
const marked = ref(new Set<number>())
const feedback = ref<HTMLElement>()
const loading = ref(true)
const judging = ref(false)
const toast = useToast()
const error = ref<string | null>(null)

const storageKey = computed(() => `qingci:practice:${props.token}`)

interface PersistedPractice {
  marked?: number[]
  index?: number
  answers?: Record<number, string>
  results?: Record<number, JudgeResult>
}

function loadPersisted(): void {
  if (typeof sessionStorage === 'undefined') return
  try {
    const raw = sessionStorage.getItem(storageKey.value)
    if (!raw) return
    const parsed = JSON.parse(raw) as PersistedPractice
    const ids = new Set(questions.value.map(q => q.id))
    if (Array.isArray(parsed.marked)) {
      marked.value = new Set(questions.value.filter(q => parsed.marked?.includes(q.id)).map(q => q.id))
    }
    if (parsed.answers && typeof parsed.answers === 'object') {
      answers.value = Object.fromEntries(
        Object.entries(parsed.answers).filter(([key, value]) => ids.has(Number(key)) && typeof value === 'string'),
      )
    }
    if (parsed.results && typeof parsed.results === 'object') {
      results.value = Object.fromEntries(
        Object.entries(parsed.results).filter(([key, result]) => ids.has(Number(key)) && result?.question_id === Number(key)),
      )
    }
    if (
      typeof parsed.index === 'number' && Number.isInteger(parsed.index) &&
      parsed.index >= 0 &&
      parsed.index < questions.value.length
    ) {
      index.value = parsed.index
    }
  } catch {
    /* 隐私模式或数据损坏时忽略 */
  }
}

function savePersisted(): void {
  if (typeof sessionStorage === 'undefined' || loading.value) return
  try {
    const payload: PersistedPractice = {
      index: index.value,
      marked: [...marked.value],
      answers: answers.value,
      results: results.value,
    }
    sessionStorage.setItem(storageKey.value, JSON.stringify(payload))
  } catch {
    /* 配额满或隐私模式忽略 */
  }
}

async function resetProgress(): Promise<void> {
  if (
    !(await dialog.confirm({
      title: '重置本场刷题进度？',
      message: '已填答案和本地判题记录将被清空，错题本中的记录不受影响。',
      tone: 'danger',
      confirmText: '重置',
    }))
  ) {
    return
  }
  marked.value.clear()
  answers.value = {}
  results.value = {}

  index.value = 0
  if (typeof sessionStorage !== 'undefined') {
    try {
      sessionStorage.removeItem(storageKey.value)
    } catch {
      /* ignore */
    }
  }
}

/** 匿名学习者标识：本地随机 UUID，错题本按它归属（见 utils/learner.ts） */
const learnerKey = getLearnerKey()

const answers = ref<Record<number, string>>({})
const results = ref<Record<number, JudgeResult>>({})
/** 错题本分组计数（服务端数据，答错/复习后刷新） */
const wrongbookCounts = ref<WrongBookCounts | null>(null)

/** 错题本在同板块内跳转：本地 `/exam/wrongbook`，生产 `exam.域名/wrongbook`。
 *  带上 `from=<token>`，错题本的「返回刷题」才能回到这一场，而不是 exam 根路径（404）。 */
const wrongBookPath = computed(
  () => `${areaPath('exam', '/wrongbook')}?from=${encodeURIComponent(props.token)}`,
)
const wrongbookTotal = computed(() => {
  const counts = wrongbookCounts.value
  return counts ? counts.due + counts.upcoming + counts.mastered : 0
})

const current = computed<ExamQuestion | null>(() => questions.value[index.value] ?? null)
const currentResult = computed<JudgeResult | null>(() =>
  current.value ? (results.value[current.value.id] ?? null) : null,
)

const answeredCount = computed(() => Object.keys(results.value).length)
const correctCount = computed(
  () => Object.values(results.value).filter((item) => item.correct === true).length,
)
const gradedCount = computed(() => Object.values(results.value).filter(r => r.correct !== null).length)
const accuracy = computed(() => gradedCount.value ? Math.round(correctCount.value / gradedCount.value * 100) + '%' : '—')
const canSubmit = computed(() => !!current.value && !!answers.value[current.value.id]?.trim())

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    questions.value = await fetchTakeQuestions(props.token)
    loadPersisted()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '加载失败'
  } finally {
    loading.value = false
  }
}

/** 拉取错题本计数。失败静默：错题本不该影响答题。 */
async function refreshWrongbook(): Promise<void> {
  try {
    wrongbookCounts.value = (await fetchWrongBook(learnerKey)).counts
  } catch {
    /* 保持原值或 null */
  }
}

function setDraft(value: string) {
  const question = current.value
  if (!question || currentResult.value || judging.value) return
  if (value) {
    answers.value = { ...answers.value, [question.id]: value }
  } else if (question.id in answers.value) {
    const next = { ...answers.value }
    delete next[question.id]
    answers.value = next
  }
}

function submit(): void {
  const question = current.value
  if (!question || judging.value || currentResult.value || !canSubmit.value) return

  const value = answers.value[question.id]!.trim()
  answers.value = { ...answers.value, [question.id]: value }

  judging.value = true
  error.value = null
  checkAnswer(props.token, question.id, value, learnerKey)
    .then((result) => {
      results.value = { ...results.value, [question.id]: result }
      // 错题登记在服务端完成（learner_key 归属，答错进本/答对推进阶段），
      // 这里只刷新入口徽标数。correct === null 是转人工，不算错也不登记。
      void refreshWrongbook()
      void nextTick(() => {
        const el = feedback.value
        if (el && el.getBoundingClientRect().bottom > window.innerHeight - 80) {
          el.scrollIntoView({ block: el.offsetHeight > window.innerHeight * .6 ? 'start' : 'end' })
        }
      })
    })
    .catch((err: unknown) => {
      toast.error(err instanceof Error ? err.message : '判题失败')
    })
    .finally(() => {
      judging.value = false
    })
}

function retry(): void {
  const question = current.value
  if (!question) return
  const nextResults = { ...results.value }
  delete nextResults[question.id]
  results.value = nextResults
  const nextAnswers = { ...answers.value }
  delete nextAnswers[question.id]
  answers.value = nextAnswers
}

/** 判定结果的展示辅助。 */
function verdictText(result: JudgeResult): string {
  if (result.needs_manual_review) return '已提交，本题需人工评判'
  return result.correct ? '回答正确' : '回答错误'
}

function resultClass(result: JudgeResult): string {
  if (result.needs_manual_review) return 'result--manual'
  return result.correct ? 'result--ok' : 'result--bad'
}

onMounted(() => {
  void load()
  void refreshWrongbook()
})
watch([index, answers, results, () => [...marked.value]], savePersisted)
function toggleMark(id: number) {
  if (marked.value.has(id)) marked.value.delete(id)
  else marked.value.add(id)
}
</script>

<template>
  <div class="practice">
    <PageState v-if="loading" kind="loading" title="正在加载题目"/>
    <PageState v-else-if="error" kind="error" title="题目加载失败" :description="error" action-label="重试" @action="load"/>
    <PageState v-else-if="!current" kind="empty" title="本场练习还没有题目" description="请稍后再试。"/>
    <AnswerWorkspace v-else :info="info" :questions="questions" :index="index" :answers="answers"
      :marked="marked" :results="results" :completed="answeredCount" :busy="judging"
      @jump="index = $event" @answer="setDraft" @mark="toggleMark">
      <template #tools>
        <span class="mobile-accuracy">正确率 <strong>{{ accuracy }}</strong></span>
      </template>
      <template #summary>
        <div class="score">
          <span>正确 <strong>{{ correctCount }}</strong></span>
          <span>正确率 <strong>{{ accuracy }}</strong></span>
        </div>
      </template>
      <template #extra="{ close }">
        <RouterLink class="book" :to="wrongBookPath">
          <BookMarked :size="18" />
          <span>错题本<small v-if="wrongbookCounts">今日待复习 {{ wrongbookCounts.due }} 道 · 共 {{ wrongbookTotal }} 道</small></span>
          <ChevronRight :size="17"/>
        </RouterLink>
        <button v-if="answeredCount || marked.size || Object.keys(answers).length"
          type="button" class="reset" @click="close(); resetProgress()"><RotateCcw :size="14"/>重置进度</button>
      </template>
      <template #feedback>
        <section v-if="currentResult" ref="feedback" class="feedback" :class="resultClass(currentResult)" role="status">
          <h3>
            <Clock3 v-if="currentResult.needs_manual_review" :size="19"/>
            <CheckCircle2 v-else-if="currentResult.correct" :size="19"/>
            <CircleX v-else :size="19"/>
            {{ verdictText(currentResult) }}
          </h3>
          <p v-if="answeredCount === questions.length" class="complete">
            本场练习已完成 · 正确 {{ correctCount }} 题<span v-if="gradedCount < answeredCount"> · 待评判 {{ answeredCount - gradedCount }} 题</span>
          </p>
          <p v-if="currentResult.answer" class="solution"><span>标准答案</span>{{ currentResult.answer }}</p>
          <p v-if="currentResult.analysis"><span>解析</span>{{ currentResult.analysis }}</p>
        </section>
      </template>
      <template #action>
        <button v-if="!currentResult" class="button button--primary" type="button"
          :disabled="judging || !canSubmit" @click="submit">{{ judging ? '判定中…' : '提交作答' }}</button>
        <button v-else class="button" type="button" @click="retry"><RotateCcw :size="15"/>重做本题</button>
      </template>
    </AnswerWorkspace>
  </div>
</template>

<style scoped>
.mobile-accuracy, .score { color:var(--color-text-muted); font-size:var(--text-sm); }
.score, .book, .reset, .feedback h3 { display:flex; align-items:center; }
.score { justify-content:space-between; gap:.5rem; margin:-.3rem 0 1rem; }
strong { margin-left:.3rem; color:var(--color-text); font-size:1rem; font-variant-numeric:tabular-nums; }
.book {
  margin-top:.9rem;
  padding:.6rem 0;
  gap:.7rem;
  color:var(--color-accent);
  border-radius:var(--radius-sm);
}
.book span { color:var(--color-text); font-size:var(--text-base); margin-right:auto; }
.book small { display:block; font-size:var(--text-xs); color:var(--color-text-muted); }
.reset { padding:0 .45rem; margin:.2rem auto 0; gap:.4rem; min-height:44px; background:none; border:0; cursor:pointer; }
.reset:hover,.book:hover span { color:var(--color-accent); }
.feedback {
  margin-top:1.25rem;
  padding:1rem 1.2rem;
  border:1px solid var(--color-border);
  border-radius:var(--radius-md);
  overflow-wrap:anywhere;
  scroll-margin-block:5rem 6rem;
}
.feedback h3 { gap:.45rem; margin:0; font-size:1rem; color:var(--color-accent); }
.feedback.result--ok { border-color:var(--color-ok-soft); }
.feedback.result--ok h3 { color:var(--color-ok); }
.feedback.result--bad { border-color:var(--color-danger-soft); }
.feedback.result--bad h3 { color:var(--color-danger); }
.feedback p { margin:.5rem 0 0; font-size:var(--text-base); white-space:pre-wrap; }
.feedback p span { color:var(--color-text-muted); margin-right:.75rem; font-size:var(--text-sm); }
.solution { font-weight:550; }
</style>
