<script setup lang="ts">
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
import { search } from '../../api/search'
import { useToast } from '../../composables/useToast'
import { areaPath } from '../../utils/nav'
import { getLearnerKey } from '../../utils/learner'
import type {
  ExamQuestion,
  JudgeResult,
  QuestionOption,
  SearchHit,
  TakeInfo,
} from '../../api/types'

const props = defineProps<{ info: TakeInfo; token: string }>()

const questions = ref<ExamQuestion[]>([])
const index = ref(0)
const loading = ref(true)
const judging = ref(false)
const toast = useToast()
const error = ref<string | null>(null)

/** 匿名学习者标识：本地随机 UUID，错题本按它归属（见 utils/learner.ts） */
const learnerKey = getLearnerKey()

const answers = ref<Record<number, string>>({})
const results = ref<Record<number, JudgeResult>>({})
/** 错题本「今日待复习」数（服务端数据，答错/复习后刷新） */
const wrongbookDue = ref<number | null>(null)

/** 错题本在同板块内跳转：本地 `/exam/wrongbook`，生产 `exam.域名/wrongbook` */
const wrongBookPath = areaPath('exam', '/wrongbook')
const selectedKeys = ref<string[]>([])
const textAnswer = ref('')

const current = computed<ExamQuestion | null>(() => questions.value[index.value] ?? null)
const currentType = computed(() => current.value?.type ?? 0)
const isMulti = computed(() => currentType.value === 2)
const isChoice = computed(() => [1, 2, 3].includes(currentType.value))
const currentResult = computed<JudgeResult | null>(() =>
  current.value ? (results.value[current.value.id] ?? null) : null,
)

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

// ---------------- 题内搜索（规划书第十二章：type=question） ----------------
//
// 题目检索必须带 exam_token：考题按考试隔离，后端会校验这场考试处于开放状态。
// 命中结果只用于**定位到题**，不展示答案——答案仍然只能靠提交作答拿到。
const searchText = ref('')
const searchHits = ref<SearchHit[]>([])
const searching = ref(false)
const searchError = ref<string | null>(null)

async function runSearch(): Promise<void> {
  const text = searchText.value.trim()
  if (!text) {
    searchHits.value = []
    return
  }
  searching.value = true
  searchError.value = null
  try {
    const data = await search({ q: text, type: 'question', examToken: props.token, limit: 20 })
    searchHits.value = data.groups.find((group) => group.type === 'question')?.items ?? []
  } catch (err) {
    searchError.value = err instanceof Error ? err.message : '搜索失败'
    searchHits.value = []
  } finally {
    searching.value = false
  }
}

function jumpToHit(hit: SearchHit): void {
  const position = questions.value.findIndex((item) => String(item.id) === hit.id)
  if (position >= 0) {
    index.value = position
  }
  searchHits.value = []
  searchText.value = ''
}

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    questions.value = await fetchTakeQuestions(props.token)
  } catch (err) {
    error.value = err instanceof Error ? err.message : '加载失败'
  } finally {
    loading.value = false
  }
}

/** 拉取错题本计数（今日待复习数）。失败静默：错题本不该影响答题。 */
async function refreshWrongbook(): Promise<void> {
  try {
    wrongbookDue.value = (await fetchWrongBook(learnerKey)).counts.due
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

function pickOption(key: string): void {
  if (currentResult.value) return // 已判定的题目不允许改答案
  if (isMulti.value) {
    selectedKeys.value = selectedKeys.value.includes(key)
      ? selectedKeys.value.filter((item) => item !== key)
      : [...selectedKeys.value, key]
  } else {
    selectedKeys.value = [key]
  }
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
  const next = { ...results.value }
  delete next[question.id]
  results.value = next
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
</script>

<template>
  <div class="practice">
    <p v-if="loading" class="state">加载中…</p>
    <p v-else-if="error" class="state">{{ error }}</p>

    <template v-else>
      <header class="bar">
        <div>
          <h1 class="bar__title">{{ info.title }}</h1>
          <p class="bar__meta">
            {{ info.mode_label }} · 共 {{ info.question_count }} 题 · 满分
            {{ info.total_score }}
          </p>
        </div>
        <p class="bar__stats">
          已答 {{ answeredCount }} · 正确 {{ correctCount }} · 正确率 {{ accuracy }}%
        </p>
      </header>

      <!-- 错题本：刷题模式无身份，错题按本机随机标识归属，服务端持久化 -->
      <p v-if="wrongbookDue !== null" class="wrongbook">
        错题本 · 今日待复习 {{ wrongbookDue }} 道
        <RouterLink class="wrongbook__link" :to="wrongBookPath">进入错题本 →</RouterLink>
      </p>

      <p v-if="!questions.length" class="state">这场刷题还没有题目。</p>

      <template v-else-if="current">
        <form class="search" @submit.prevent="runSearch">
          <input
            v-model="searchText"
            class="search__input"
            type="search"
            maxlength="100"
            placeholder="在本场题目里搜索关键词…"
          />
          <button class="button button--sm" type="submit" :disabled="searching">
            {{ searching ? '搜索中…' : '搜索题目' }}
          </button>
        </form>
        <p v-if="searchError" class="state">{{ searchError }}</p>
        <ul v-else-if="searchHits.length" class="search__hits">
          <li v-for="hit in searchHits" :key="hit.id">
            <button class="link" type="button" @click="jumpToHit(hit)">
              第 {{ hit.order_no }} 题 · {{ hit.type_label }} · {{ hit.stem }}
            </button>
          </li>
        </ul>

        <main class="card">
          <p class="card__meta">
            <span class="badge">{{ current.type_label }}</span>
            <span>第 {{ index + 1 }} / {{ questions.length }} 题</span>
            <span>{{ current.score }} 分</span>
          </p>

          <h2 class="card__stem">{{ current.stem }}</h2>

          <div v-if="displayOptions.length" class="options">
            <button
              v-for="option in displayOptions"
              :key="option.key"
              class="option"
              :class="{
                'is-picked': selectedKeys.includes(option.key),
                'is-correct': currentResult && option.key === currentResult.answer,
                'is-wrong':
                  currentResult?.correct === false && selectedKeys.includes(option.key),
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
            placeholder="请输入作答"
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

          <div class="actions">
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

        <nav class="dots">
          <button
            v-for="(question, position) in questions"
            :key="question.id"
            class="dot"
            :class="{
              'is-current': position === index,
              'is-correct': results[question.id]?.correct === true,
              'is-wrong': results[question.id]?.correct === false,
              'is-done': results[question.id] && results[question.id].correct === null,
            }"
            type="button"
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
  background: var(--color-surface-soft);
  color: var(--color-text);
  font-size: 0.875rem;
}

.search__input:focus {
  outline: none;
  border-color: var(--color-accent);
}

.search__hits {
  margin: 0 0 1rem;
  padding: 0;
  list-style: none;
}

.search__hits li {
  padding: 0.35rem 0;
  border-bottom: 1px solid var(--color-border-soft);
  font-size: 0.8125rem;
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
  padding: 0;
  border: none;
  background: none;
  font-size: 0.8125rem;
  color: var(--color-accent);
  text-align: left;
  cursor: pointer;
}

.dots {
  display: flex;
  flex-wrap: wrap;
  gap: 0.35rem;
  margin-top: 1.5rem;
}

.dot {
  width: 1.85rem;
  height: 1.85rem;
  padding: 0;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: transparent;
  font-size: 0.75rem;
  color: var(--color-text-muted);
  cursor: pointer;
}

.dot.is-current {
  border-color: var(--color-accent);
  color: var(--color-accent);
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
