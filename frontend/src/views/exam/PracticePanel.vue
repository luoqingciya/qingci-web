<script setup lang="ts">
import QuestionShortcuts from './QuestionShortcuts.vue'
/**
 * 刷题面板（规划书 11.1 / 11.4）。
 *
 * 由 `ExamTakeView` 在确认模式为「刷题」后渲染，考试信息通过 props 传入，
 * 因此本组件只负责取题目与判题。
 *
 * 逐题作答 → 提交后立即判定并展示标准答案与解析（刷题模式的核心价值）。
 * 题目列表接口**不下发答案**，答案只在本组件提交作答后由判题接口返回。
 */
import { computed, onMounted, ref, watch } from 'vue'

import { checkAnswer, fetchTakeQuestions, fetchWrongBook } from '../../api/exam'
import type { WrongBookCounts } from '../../api/types'
import PageState from '../../components/PageState.vue'
import { useDialog } from '../../composables/useDialog'
import { useToast } from '../../composables/useToast'
import { areaPath } from '../../utils/nav'
import { getLearnerKey } from '../../utils/learner'
import type { ExamQuestion, JudgeResult, QuestionOption, TakeInfo } from '../../api/types'

const props = defineProps<{ info: TakeInfo; token: string }>()

const dialog = useDialog()
const questions = ref<ExamQuestion[]>([])
const index = ref(0)
const marked = ref(new Set<number>())
const questionCard = ref<HTMLElement | null>(null)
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
    if (Array.isArray(parsed.marked)) {
      marked.value = new Set(questions.value.filter(q => parsed.marked?.includes(q.id)).map(q => q.id))
    }
    if (parsed.answers && typeof parsed.answers === 'object') {
      answers.value = parsed.answers
    }
    if (parsed.results && typeof parsed.results === 'object') {
      results.value = parsed.results
    }
    if (
      typeof parsed.index === 'number' &&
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
  selectedKeys.value = []
  textAnswer.value = ''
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
const selectedKeys = ref<string[]>([])
const textAnswer = ref('')

const current = computed<ExamQuestion | null>(() => questions.value[index.value] ?? null)
const currentType = computed(() => current.value?.type ?? 0)
const isMulti = computed(() => currentType.value === 2)
const isChoice = computed(() => [1, 2, 3].includes(currentType.value))
const currentResult = computed<JudgeResult | null>(() =>
  current.value ? (results.value[current.value.id] ?? null) : null,
)

/**
 * 正确选项集合。
 *
 * 多选题的答案形如 ``"A,C"``，早期实现直接用 ``option.key === answer`` 判高亮，
 * 多选题永远不成立（没有任何单个 key 等于整串），提交后看不到哪几个是对的。
 */
const correctKeys = computed<string[]>(() => {
  const answer = currentResult.value?.answer
  if (!answer) return []
  return answer
    .split(/[,，\s]+/)
    .map((key) => key.trim())
    .filter(Boolean)
})

/** 判断题在没给选项时提供「对 / 错」两个按钮。 */
const displayOptions = computed<QuestionOption[]>(() => {
  const question = current.value
  if (!question) return []
  if (question.type === 3 && !question.options.length) {
    return [
      { key: '对', text: '正确' },
      { key: '错', text: '错误' },
    ]
  }
  return question.options
})

const answeredCount = computed(() => Object.keys(results.value).length)
const correctCount = computed(
  () => Object.values(results.value).filter((item) => item.correct === true).length,
)
const accuracy = computed(() =>
  answeredCount.value ? Math.round((correctCount.value / answeredCount.value) * 100) : 0,
)
const canSubmit = computed(() =>
  isChoice.value ? selectedKeys.value.length > 0 : textAnswer.value.trim().length > 0,
)

// ---------------- 题内搜索 ----------------
//
// 题目**已经全量拉到了前端**，因此在本地过滤即可：零延迟、不受限流影响、
// 也不依赖 Meilisearch（未启用时原先会直接报 503，搜索框形同废件）。
// 只匹配题干与选项文字——答案与解析不在题目接口里，本就不可能被搜出来。
const searchText = ref('')

/** 命中题号（0 基），用于「第 N 题」定位。 */
const searchHits = computed(() => {
  const keyword = searchText.value.trim().toLowerCase()
  if (!keyword) return []
  return questions.value
    .map((question, position) => ({ question, position }))
    .filter(({ question }) => {
      if (question.stem.toLowerCase().includes(keyword)) return true
      return question.options.some((option) => option.text.toLowerCase().includes(keyword))
    })
})

const searchHasKeyword = computed(() => searchText.value.trim().length > 0)

function jumpToHit(position: number): void {
  index.value = position
  searchText.value = ''
}

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    questions.value = await fetchTakeQuestions(props.token)
    loadPersisted()
    syncForm()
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

/** 切换题目时把该题已保存的作答与结果回填到表单。 */
function syncForm(): void {
  const question = current.value
  if (!question) return
  const saved = answers.value[question.id] ?? ''
  if (isChoice.value) {
    selectedKeys.value = saved ? saved.split(',') : []
    textAnswer.value = ''
  } else {
    textAnswer.value = saved
    selectedKeys.value = []
  }
}

function syncDraftToAnswers(): void {
  const question = current.value
  if (!question || currentResult.value) return
  const value = isChoice.value ? selectedKeys.value.join(',') : textAnswer.value
  if (value) {
    answers.value = { ...answers.value, [question.id]: value }
  } else if (question.id in answers.value) {
    const next = { ...answers.value }
    delete next[question.id]
    answers.value = next
  }
}

function pickOption(key: string): void {
  if (currentResult.value) return // 已判定的题目不允许改答案
  if (isMulti.value) {
    selectedKeys.value = selectedKeys.value.includes(key)
      ? selectedKeys.value.filter((item) => item !== key)
      : [...selectedKeys.value, key]
  } else {
    selectedKeys.value = [key]
  }
  syncDraftToAnswers()
}

function submit(): void {
  const question = current.value
  if (!question || !canSubmit.value) return

  const value = isChoice.value ? selectedKeys.value.join(',') : textAnswer.value.trim()
  answers.value = { ...answers.value, [question.id]: value }

  judging.value = true
  error.value = null
  checkAnswer(props.token, question.id, value, learnerKey)
    .then((result) => {
      results.value = { ...results.value, [question.id]: result }
      // 错题登记在服务端完成（learner_key 归属，答错进本/答对推进阶段），
      // 这里只刷新入口徽标数。correct === null 是转人工，不算错也不登记。
      void refreshWrongbook()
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
  selectedKeys.value = []
  textAnswer.value = ''
}

function go(delta: number): void {
  const next = index.value + delta
  if (next < 0 || next >= questions.value.length) return
  index.value = next
}

function jump(target: number): void {
  index.value = target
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
watch(index, syncForm)
watch(questions, syncForm)
watch([index, answers, results, () => [...marked.value]], savePersisted)
function toggleMark(id: number) {
  if (marked.value.has(id)) marked.value.delete(id)
  else marked.value.add(id)
}

watch(index, () => {
  const card = questionCard.value
  if (card && card.getBoundingClientRect().top < 0) card.scrollIntoView({ block: 'start' })
}, { flush: 'post' })
</script>

<template>
  <div class="practice">
    <PageState v-if="loading" kind="loading" title="正在加载题目" />
    <PageState
      v-else-if="error"
      kind="error"
      title="题目加载失败"
      :description="error"
      action-label="重试"
      @action="load"
    />

    <template v-else>
      <header class="bar">
        <div>
          <h1 class="bar__title">{{ info.title }}</h1>
          <p class="bar__meta">
            {{ info.mode_label }} · 共 {{ info.question_count }} 题 · 满分
            {{ info.total_score }}
          </p>
        </div>
        <div class="bar__right">
          <p class="bar__stats">
            已答 {{ answeredCount }} · 正确 {{ correctCount }} · 正确率 {{ accuracy }}%
          </p>
          <button
            v-if="answeredCount > 0 || Object.keys(answers).length > 0"
            class="link"
            type="button"
            @click="resetProgress"
          >
            重置进度
          </button>
        </div>
      </header>

      <!-- 错题本：刷题模式无身份，错题按本机随机标识归属，服务端持久化 -->
      <p v-if="wrongbookCounts" class="wrongbook">
        错题本 · 共 {{ wrongbookTotal }} 道 · 今日待复习 {{ wrongbookCounts.due }} 道
        <RouterLink class="wrongbook__link" :to="wrongBookPath">进入错题本 →</RouterLink>
      </p>

      <p v-if="!questions.length" class="state">这场刷题还没有题目。</p>

      <template v-else-if="current">
        <div class="search">
          <input
            v-model="searchText"
            class="search__input"
            type="search"
            maxlength="100"
            aria-label="搜索题干或选项"
            placeholder="在本场题目里搜索题干或选项…"
          />
          <button
            v-if="searchHasKeyword"
            class="button button--sm"
            type="button"
            @click="searchText = ''"
          >
            清除
          </button>
        </div>
        <ul v-if="searchHits.length" class="search__hits">
          <li v-for="hit in searchHits" :key="hit.question.id">
            <button class="link" type="button" @click="jumpToHit(hit.position)">
              第 {{ hit.position + 1 }} 题 · {{ hit.question.type_label }} · {{ hit.question.stem }}
            </button>
          </li>
        </ul>
        <p v-else-if="searchHasKeyword" class="state state--inline">
          没有匹配「{{ searchText.trim() }}」的题目。
        </p>

        <main class="card" ref="questionCard">
          <p class="card__meta">
            <span class="badge">{{ current.type_label }}</span>
            <span>第 {{ index + 1 }} / {{ questions.length }} 题</span>
            <span>{{ current.score }} 分</span>
            <button class="link mark" type="button" :aria-pressed="marked.has(current.id)" @click="toggleMark(current.id)">
              {{ marked.has(current.id) ? '★ 已标记' : '☆ 标记' }}
            </button>
          </p>

          <h2 class="card__stem">{{ current.stem }}</h2>

          <div v-if="displayOptions.length" class="options">
            <button
              v-for="option in displayOptions"
              :key="option.key"
              class="option" :aria-pressed="selectedKeys.includes(option.key)"
              :class="{
                'is-picked': !currentResult && selectedKeys.includes(option.key),
                'is-correct': Boolean(currentResult) && correctKeys.includes(option.key),
                'is-wrong':
                  currentResult?.correct === false &&
                  selectedKeys.includes(option.key) &&
                  !correctKeys.includes(option.key),
              }"
              type="button"
              :disabled="Boolean(currentResult)"
              @click="pickOption(option.key)"
            >
              <span class="option__key">{{ option.key }}</span>
              <span>{{ option.text }}</span>
            </button>
          </div>

          <textarea
            v-else
            v-model="textAnswer"
            class="input"
            :rows="current.type === 6 || current.type === 5 ? 6 : 2"
            :disabled="Boolean(currentResult)"
            aria-label="作答内容" placeholder="请输入作答"
            @input="syncDraftToAnswers"
          />

          <p v-if="error" class="alert">{{ error }}</p>

          <!-- 判定结果 -->
          <div v-if="currentResult" class="result" :class="resultClass(currentResult)">
            <p class="result__verdict">{{ verdictText(currentResult) }}</p>
            <p v-if="currentResult.answer" class="result__answer">
              标准答案：{{ currentResult.answer }}
            </p>
            <p v-if="currentResult.analysis" class="result__analysis">
              解析：{{ currentResult.analysis }}
            </p>
          </div>

          <div class="actions question-actions">
            <button class="button button--sm" type="button" :disabled="index === 0" @click="go(-1)">
              上一题
            </button>
            <button
              v-if="!currentResult"
              class="button button--sm button--primary"
              type="button"
              :disabled="judging || !canSubmit"
              @click="submit"
            >
              {{ judging ? '判定中…' : '提交作答' }}
            </button>
            <button v-else class="button button--sm" type="button" @click="retry">重做本题</button>
            <button
              class="button button--sm"
              type="button"
              :disabled="index >= questions.length - 1"
              @click="go(1)"
            >
              下一题
            </button>
          </div>
        </main>

        <QuestionShortcuts :questions="questions" :index="index" :answers="answers" :marked="marked" :results="results" @jump="jump" />
      <p class="question-key">题号 · 绿色正确 · 红色错误 · ★ 已标记 {{ marked.size }}</p>
        <nav class="dots" aria-label="题目导航">
          <button
            v-for="(question, position) in questions"
            :key="question.id"
            class="dot"
            :class="{
              'is-answered': !results[question.id] && Boolean(answers[question.id]?.trim()),
              'is-correct': results[question.id]?.correct === true,
              'is-wrong': results[question.id]?.correct === false,
              'is-done': results[question.id] && results[question.id].correct === null,
              'is-marked': marked.has(question.id),
              'is-current': position === index,
            }"
            :aria-current="position === index ? 'step' : undefined"
            type="button"
            :aria-label="`第 ${position + 1} 题，${results[question.id] ? '已判定' : answers[question.id]?.trim() ? '已答' : '未答'}${marked.has(question.id) ? '，已标记' : ''}`"
            @click="jump(position)"
          >
            {{ position + 1 }}
          </button>
        </nav>
      </template>
    </template>
  </div>
</template>

<style scoped>
/* 本组件自 P6a 起一直没有样式块，所有类名都落到了浏览器默认样式上。
   这里补齐，视觉语言与 ExamPanel 保持一致。 */
.practice {
  max-width: 46rem;
  margin: 0 auto;
  padding: 2.5rem 1.25rem 4rem;
}

.state {
  padding: 3rem 1.25rem;
  text-align: center;
  color: var(--color-text-muted);
}

/* 「没有匹配的题目」这类行内空态：不该占三行高度 */
.state--inline {
  padding: 0.75rem 0;
  font-size: var(--text-sm);
  text-align: left;
}

.bar {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-end;
  justify-content: space-between;
  gap: 1rem;
  margin-bottom: 1.25rem;
}

.bar__title {
  margin: 0 0 0.3rem;
  font-size: 1.25rem;
  font-weight: 600;
}

.bar__meta {
  margin: 0;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}

.bar__right {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.75rem;
}

.bar__stats {
  margin: 0;
  font-size: 0.8125rem;
  font-variant-numeric: tabular-nums;
  color: var(--color-accent);
}

.search {
  display: flex;
  flex-wrap: wrap;
  gap: 0.6rem;
  margin-bottom: 0.9rem;
}

.search__input {
  flex: 1;
  min-width: 12rem;
  padding: 0.45rem 0.7rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-input);
  color: var(--color-text);
  font-size: 0.875rem;
}

.search__input:focus {
  outline: none;
  border-color: var(--color-accent);
}

.search__hits {
  max-height: 14rem;
  overflow-y: auto;
  margin: 0 0 1rem;
  padding: 0;
  list-style: none;
}

.search__hits li {
  padding: 0.35rem 0;
  border-bottom: 1px solid var(--color-border-soft);
  font-size: 0.8125rem;
}

.search__hits .link {
  display: block;
  width: 100%;
  white-space: normal;
  word-break: break-word;
  text-align: left;
}

.card {
  padding: 1.25rem;
}

.card__meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  margin: 0 0 1rem;
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.card__stem {
  margin: 0 0 1.1rem;
  font-size: 1.0625rem;
  font-weight: 500;
  line-height: 1.7;
  white-space: pre-wrap;
}

.badge {
  padding: 0.05rem 0.45rem;
}

.options {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}

.option {
  display: flex;
  align-items: flex-start;
  gap: 0.6rem;
  padding: 0.6rem 0.8rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--color-text);
  font-size: 0.9375rem;
  text-align: left;
  cursor: pointer;
  transition:
    border-color 0.2s ease,
    background 0.2s ease;
}

.option:hover {
  border-color: var(--color-border-strong);
}

.option.is-picked {
  border-color: var(--color-accent);
  background: var(--color-accent-soft);
}

/* 必须排在 .option 之后，避免懒加载 scoped 选择器盖掉 global.css 里的红绿高亮 */
.option.is-correct {
  border-color: var(--color-ok-soft);
  background: var(--color-ok-bg);
}

.option.is-correct .option__key {
  color: var(--color-ok);
}

.option.is-wrong {
  border-color: var(--color-danger-soft);
  background: var(--color-danger-bg);
}

.option.is-wrong .option__key {
  color: var(--color-danger);
}

.option__key {
  flex-shrink: 0;
  min-width: 1.25rem;
  color: var(--color-text-muted);
}

.input {
  width: 100%;
  padding: 0.55rem 0.7rem;
  font-size: 0.9375rem;
  line-height: 1.7;
  resize: vertical;
}

.actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.6rem;
  margin-top: 1.25rem;
}

.link {
  text-align: left;
}

.dots {
  display: flex;
  flex-wrap: wrap;
  gap: 0.35rem;
  margin-top: 1.5rem;
}

.dot {
  width: 2.25rem;
  height: 2.25rem;
  padding: 0;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: transparent;
  font-size: 0.75rem;
  color: var(--color-text-muted);
  cursor: pointer;
}

.dot.is-correct {
  border-color: var(--color-ok-soft);
  color: var(--color-ok);
}

.dot.is-wrong {
  border-color: var(--color-danger-soft);
  color: var(--color-danger);
}

.dot.is-done {
  border-color: var(--color-warn-soft);
  color: var(--color-warn);
}

.dot.is-current {
  border-color: var(--color-accent);
  color: var(--color-accent);
  box-shadow: 0 0 0 2px var(--color-accent);
}

.alert {
  margin: 0 0 1rem;
  padding: 0.6rem 0.8rem;
  font-size: 0.8125rem;
}

/* 错题本入口：一行轻提示，不抢答题区的注意力 */
.wrongbook {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.5rem;
  margin: 0 0 0.9rem;
  padding: 0.4rem 0.7rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-sm);
  background: var(--color-surface-soft);
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.wrongbook__link {
  color: var(--color-accent);
}

.wrongbook__link:hover {
  text-decoration: underline;
  text-underline-offset: 3px;
}
</style>
