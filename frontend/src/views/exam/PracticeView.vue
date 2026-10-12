<script setup lang="ts">
/**
 * 刷题页（规划书 11.1 / 11.4）：凭 token 公开访问。
 *
 * 逐题作答 → 提交后立即判定并展示标准答案与解析（刷题模式的核心价值）。
 * 题目列表接口**不下发答案**，答案只在本页提交作答后由判题接口返回。
 */
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'

import { checkAnswer, fetchTakeInfo, fetchTakeQuestions } from '../../api/exam'
import { ApiError } from '../../api/client'
import type { ExamQuestion, JudgeResult, QuestionOption, TakeInfo } from '../../api/types'
import { setPageMeta } from '../../composables/usePageMeta'

const route = useRoute()

const token = computed(() => String(route.params.token ?? ''))

const info = ref<TakeInfo | null>(null)
const questions = ref<ExamQuestion[]>([])
const index = ref(0)
const loading = ref(true)
const judging = ref(false)
const error = ref<string | null>(null)
const unavailable = ref<string | null>(null)

const answers = ref<Record<number, string>>({})
const results = ref<Record<number, JudgeResult>>({})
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

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  unavailable.value = null
  try {
    const [takeInfo, list] = await Promise.all([
      fetchTakeInfo(token.value),
      fetchTakeQuestions(token.value),
    ])
    info.value = takeInfo
    questions.value = list
    setPageMeta({ title: `${takeInfo.title} · 刷题` })
  } catch (err) {
    if (err instanceof ApiError && (err.code === 33001 || err.code === 33003)) {
      unavailable.value = err.message
    } else {
      error.value = err instanceof Error ? err.message : '加载失败'
    }
  } finally {
    loading.value = false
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
  checkAnswer(token.value, question.id, value)
    .then((result) => {
      results.value = { ...results.value, [question.id]: result }
    })
    .catch((err: unknown) => {
      error.value = err instanceof Error ? err.message : '判题失败'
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

onMounted(load)
watch(index, syncForm)
watch(questions, syncForm)
</script>

<template>
  <div class="practice">
    <p v-if="loading" class="state">加载中…</p>

    <div v-else-if="unavailable" class="state">
      <p class="state__title">{{ unavailable }}</p>
      <p class="state__hint">请向出题人确认链接是否仍然有效。</p>
    </div>

    <div v-else-if="error && !info" class="state">
      <p class="state__title">加载失败</p>
      <p class="state__hint">{{ error }}</p>
    </div>

    <template v-else-if="info">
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

      <p v-if="!questions.length" class="state">这场刷题还没有题目。</p>

      <template v-else-if="current">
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
            <button class="button" type="button" :disabled="index === 0" @click="go(-1)">
              上一题
            </button>
            <button
              v-if="!currentResult"
              class="button button--primary"
              type="button"
              :disabled="judging || !canSubmit"
              @click="submit"
            >
              {{ judging ? '判定中…' : '提交作答' }}
            </button>
            <button v-else class="button" type="button" @click="retry">重做本题</button>
            <button
              class="button"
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
