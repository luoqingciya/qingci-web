<script setup lang="ts">
/**
 * 考试模式考生面板（规划书 11.3 / 11.10 / 11.11）。
 *
 * 三个阶段：入口（名单校验 + 知情同意）→ 答题（倒计时、自动保存）→ 提交。
 * 倒计时到点会**自动提交**，与服务端的惰性超时判定形成双保险。
 *
 * 进入答题阶段后启动监考（`useProctor`）：环境采集、切屏上报、屏幕抓拍、心跳。
 * 交卷前必须 `await proctor.stop()`，否则最后一批事件会撞上「答卷已提交」被拒。
 */
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'

import {
  fetchExamResult,
  saveExamAnswer,
  startExam,
  submitExam,
} from '../../api/exam'
import { ApiError } from '../../api/client'
import type {
  ExamQuestion,
  ExamResult,
  QuestionOption,
  StartExamResult,
  TakeInfo,
} from '../../api/types'
import { EXAM_MODE, SCREEN_SHARE_LABELS } from '../../api/types'
import { useDialog } from '../../composables/useDialog'
import { useExamGuard } from '../../composables/useExamGuard'
import { SNAPSHOT_LIMIT, useProctor } from '../../composables/useProctor'
import ExamResultPanel from './ExamResultPanel.vue'

const props = defineProps<{ info: TakeInfo; token: string }>()

const dialog = useDialog()

type Phase = 'entry' | 'answering' | 'submitted'

const SAVE_DEBOUNCE_MS = 800

const phase = ref<Phase>('entry')
const busy = ref(false)
const error = ref<string | null>(null)
const notice = ref<string | null>(null)

// 入口表单
const name = ref('')
const studentNo = ref('')
const consent = ref(false)

// 答题状态
const session = ref<StartExamResult | null>(null)
const answers = ref<Record<number, string>>({})
const index = ref(0)
const selectedKeys = ref<string[]>([])
const textAnswer = ref('')
const remainingMs = ref(0)
const saving = ref(false)

// 提交后
const result = ref<ExamResult | null>(null)
const resultStudentNo = ref('')

let countdownTimer: number | undefined
let saveTimer: number | undefined
/** 正在飞行中的保存请求；提交前必须等它们全部落地，否则会丢分。 */
const inFlight = new Set<Promise<void>>()
/** 各题累计耗时（秒），随保存一起上报，供报告页展示「每题耗时」。 */
const timeSpent = ref<Record<number, number>>({})
/** 当前题开始计时的时刻；切题时结算并重置。 */
let questionEnteredAt = 0

const questions = computed<ExamQuestion[]>(() => session.value?.questions ?? [])
const current = computed<ExamQuestion | null>(() => questions.value[index.value] ?? null)
const isMulti = computed(() => current.value?.type === 2)
const isChoice = computed(() => [1, 2, 3].includes(current.value?.type ?? 0))
const answeredCount = computed(
  () => Object.values(answers.value).filter((value) => value.trim()).length,
)

// ---------------- 监考（规划书 11.5 / 11.6） ----------------

const {
  screenShare,
  snapshotsUsed,
  tabHiddenCount,
  windowBlurCount,
  clientInfoSent,
  start: startProctor,
  stop: stopProctor,
  requestScreenShare,
  reportViolation,
} = useProctor({
  token: props.token,
  // 答卷凭证要等 start 接口返回才有，故用取值函数
  submissionToken: () => session.value?.submission_token ?? '',
  currentQuestionNo: () => (questions.value.length ? index.value + 1 : null),
})

/**
 * 防作弊约束（全屏 / 粘贴拦截 / 多开检测）。
 *
 * 只在**考试模式**启用：刷题模式没有监考语义，禁用粘贴反而碍事。
 * 所有信号只上报，是否处置由监考人判断。
 */
const { duplicateTab, fullscreen, requestFullscreen } = useExamGuard({
  token: props.token,
  enabled: () => props.info.mode === EXAM_MODE.EXAM && phase.value === 'answering',
  report: reportViolation,
})

const screenShareLabel = computed(() =>
  screenShare.value ? SCREEN_SHARE_LABELS[screenShare.value] : '准备中',
)

/** 屏幕共享不可用时给出重新授权的入口，而不是静默降级。 */
const canRetryScreenShare = computed(
  () => screenShare.value === 'denied' || screenShare.value === 'stopped',
)

const snapshotLimit = SNAPSHOT_LIMIT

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

const remainingLabel = computed(() => {
  const total = Math.floor(remainingMs.value / 1000)
  const hours = Math.floor(total / 3600)
  const minutes = Math.floor((total % 3600) / 60)
  const seconds = total % 60
  const pad = (value: number) => String(value).padStart(2, '0')
  return hours > 0
    ? `${pad(hours)}:${pad(minutes)}:${pad(seconds)}`
    : `${pad(minutes)}:${pad(seconds)}`
})

const isUrgent = computed(() => remainingMs.value > 0 && remainingMs.value <= 5 * 60 * 1000)

// ---------------- 倒计时 ----------------

function stopCountdown(): void {
  if (countdownTimer !== undefined) {
    window.clearInterval(countdownTimer)
    countdownTimer = undefined
  }
}

function startCountdown(deadline: string | null): void {
  stopCountdown()
  if (!deadline) return
  const target = new Date(deadline).getTime()
  const tick = (): void => {
    remainingMs.value = Math.max(0, target - Date.now())
    if (remainingMs.value === 0) {
      stopCountdown()
      void doSubmit(true)
    }
  }
  tick()
  countdownTimer = window.setInterval(tick, 1000)
}

// ---------------- 入口 ----------------

async function begin(): Promise<void> {
  busy.value = true
  error.value = null
  try {
    const data = await startExam(props.token, {
      name: name.value.trim(),
      student_no: studentNo.value.trim(),
      consent: consent.value,
    })
    session.value = data
    resultStudentNo.value = data.student_no
    answers.value = { ...(data.saved_answers ?? {}) }
    phase.value = 'answering'
    index.value = 0
    syncForm()
    // 开始为第一题计时
    questionEnteredAt = Date.now()
    startCountdown(data.deadline)
    // 监考不阻塞答题：失败只在控制台留痕，考生界面不弹错
    void startProctor()
    // 尝试进入全屏。这里是 await 之后，已不在用户手势上下文里，浏览器多半会拒绝
    // ——拒绝了就静默降级，界面上另有「进入全屏」按钮让考生自己点。
    void requestFullscreen()
  } catch (err) {
    if (err instanceof ApiError && err.code === 33004) {
      // 已提交（含超时自动提交）：直接进入查看成绩
      notice.value = err.message
      phase.value = 'submitted'
      await loadResult()
    } else {
      error.value = err instanceof Error ? err.message : '无法开始考试'
    }
  } finally {
    busy.value = false
  }
}

// ---------------- 作答 ----------------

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
  if (isMulti.value) {
    selectedKeys.value = selectedKeys.value.includes(key)
      ? selectedKeys.value.filter((item) => item !== key)
      : [...selectedKeys.value, key]
  } else {
    selectedKeys.value = [key]
  }
  commitCurrent()
}

function commitCurrent(): void {
  const question = current.value
  if (!question) return
  const value = isChoice.value ? selectedKeys.value.join(',') : textAnswer.value
  answers.value = { ...answers.value, [question.id]: value }
  scheduleSave()
}

function scheduleSave(): void {
  cancelPendingSave()
  saveTimer = window.setTimeout(() => {
    void flushSave()
  }, SAVE_DEBOUNCE_MS)
}

function cancelPendingSave(): void {
  if (saveTimer !== undefined) {
    window.clearTimeout(saveTimer)
    saveTimer = undefined
  }
}

/**
 * 结算当前题的计时并重置起点。
 *
 * 反复调用是安全的：每次都把「本段时长」并入总数后重新起算，
 * 因此上报的始终是**累计值**而不是增量，重复保存不会重复计时。
 */
function accumulateTime(): void {
  const question = current.value
  if (!question || !questionEnteredAt) return
  const elapsed = Math.round((Date.now() - questionEnteredAt) / 1000)
  questionEnteredAt = Date.now()
  if (elapsed > 0) {
    timeSpent.value = {
      ...timeSpent.value,
      [question.id]: (timeSpent.value[question.id] ?? 0) + elapsed,
    }
  }
}

/**
 * 发一次保存请求，并把它登记到在途集合里。
 *
 * 在途集合是提交前「等所有保存落地」的依据：切题时的保存是 fire-and-forget，
 * 若不等待，考生切完题立刻交卷就可能丢掉上一题。
 */
function sendAnswer(
  questionId: number,
  value: string,
  label: string,
  seconds: number | undefined,
): Promise<void> {
  const sessionData = session.value
  if (!sessionData) return Promise.resolve()

  const task = (async () => {
    saving.value = true
    try {
      await saveExamAnswer(props.token, {
        submission_token: sessionData.submission_token,
        question_id: questionId,
        user_answer: value,
        time_spent_sec: seconds,
      })
      notice.value = `已保存${label}`
    } catch (err) {
      if (err instanceof ApiError && err.code === 33004) {
        notice.value = err.message
        stopCountdown()
        phase.value = 'submitted'
        await loadResult()
        return
      }
      error.value = err instanceof Error ? err.message : '保存失败'
    } finally {
      saving.value = false
    }
  })()

  inFlight.add(task)
  void task.finally(() => inFlight.delete(task))
  return task
}

/** 保存当前题。返回的 Promise 可 await，用于提交前确保落盘。 */
function flushSave(): Promise<void> {
  const question = current.value
  if (!question) return Promise.resolve()
  // 先把本段计时并入总数，再连同作答一起上报
  accumulateTime()
  const position = questions.value.findIndex((item) => item.id === question.id) + 1
  return sendAnswer(
    question.id,
    answers.value[question.id] ?? '',
    `第 ${position} 题`,
    timeSpent.value[question.id],
  )
}

/** 等所有在途保存结束（含切题时 fire-and-forget 发出的那些）。 */
async function waitForSaves(): Promise<void> {
  while (inFlight.size > 0) {
    await Promise.allSettled([...inFlight])
  }
}

function go(delta: number): void {
  const next = index.value + delta
  if (next < 0 || next >= questions.value.length) return
  void flushSave()
  index.value = next
}

function jump(target: number): void {
  void flushSave()
  index.value = target
}

// ---------------- 提交 ----------------

async function doSubmit(auto = false): Promise<void> {
  const sessionData = session.value
  if (!sessionData) return

  if (!auto) {
    const unanswered = questions.value.length - answeredCount.value
    const hint = unanswered > 0 ? `还有 ${unanswered} 题未作答，` : ''
    if (
      !(await dialog.confirm({ title: '提交答卷？', message: `${hint}提交后不能修改。`, confirmText: '提交' }))
    )
      return
  }

  busy.value = true
  error.value = null
  stopCountdown()

  // 自动保存有 800ms 防抖：考生选完最后一个选项立刻点提交时，这一题还没发出去。
  // 必须取消防抖、把当前题补发，并等所有在途保存落地，否则会丢分。
  cancelPendingSave()
  await flushSave()
  await waitForSaves()

  // 再停监考并投递最后一批事件；否则事件会撞上「答卷已提交」
  await stopProctor()
  try {
    await submitExam(props.token, sessionData.submission_token)
    notice.value = auto ? '已超时，系统自动提交了答卷' : '答卷已提交'
    phase.value = 'submitted'
    await loadResult()
  } catch (err) {
    if (err instanceof ApiError && err.code === 33004) {
      phase.value = 'submitted'
      await loadResult()
    } else {
      error.value = err instanceof Error ? err.message : '提交失败'
    }
  } finally {
    busy.value = false
  }
}

// ---------------- 成绩 ----------------

async function loadResult(): Promise<void> {
  const no = resultStudentNo.value.trim()
  if (!no) return
  error.value = null
  try {
    result.value = await fetchExamResult(props.token, no)
  } catch (err) {
    if (err instanceof ApiError && err.code === 33006) {
      // 尚未提交，暂无成绩
      result.value = null
    } else {
      error.value = err instanceof Error ? err.message : '成绩查询失败'
    }
  }
}

function lookupResult(): void {
  if (!resultStudentNo.value.trim()) {
    error.value = '请输入学号'
    return
  }
  void loadResult()
}

onMounted(() => {
  resultStudentNo.value = ''
})

onUnmounted(() => {
  stopCountdown()
  cancelPendingSave()
})

watch(index, () => {
  syncForm()
  // 切到新题：重新起算计时（离开的那题已在 flushSave 里结算过）
  questionEnteredAt = Date.now()
})
</script>

<template>
  <div class="exam">
    <p v-if="error" class="alert">{{ error }}</p>
    <p v-else-if="notice" class="ok">{{ notice }}</p>

    <!-- 入口 -->
    <section v-if="phase === 'entry'" class="card">
      <h1 class="card__title">{{ info.title }}</h1>
      <p class="card__meta">
        {{ info.mode_label }} · 共 {{ info.question_count }} 题
        <template v-if="info.duration_min">· 限时 {{ info.duration_min }} 分钟</template>
      </p>

      <div class="consent">
        <p class="consent__title">知情同意</p>
        <ol class="consent__list">
          <li>本次考试将记录页面切换、窗口失焦等行为。</li>
          <li>可能请求屏幕共享权限，按随机间隔截取屏幕内容用于监考。</li>
          <li>将采集 IP、浏览器、操作系统等环境信息。</li>
          <li>截屏仅用于本次考试监考，考试结束后按策略自动删除。</li>
        </ol>
      </div>

      <label class="field">
        <span class="field__label">姓名</span>
        <input v-model="name" class="input" type="text" maxlength="64" placeholder="请输入姓名" />
      </label>
      <label class="field">
        <span class="field__label">学号</span>
        <input
          v-model="studentNo"
          class="input"
          type="text"
          maxlength="64"
          placeholder="请输入学号"
        />
      </label>
      <label class="confirm">
        <input v-model="consent" type="checkbox" />
        <span>我已阅读并同意上述条款</span>
      </label>

      <div class="actions">
        <button
          class="button button--primary"
          type="button"
          :disabled="busy || !consent || !name.trim() || !studentNo.trim()"
          @click="begin"
        >
          {{ busy ? '校验中…' : '开始答题' }}
        </button>
      </div>

      <div class="lookup">
        <span class="field__label">已交卷？</span>
        <input
          v-model="resultStudentNo"
          class="input input--inline"
          type="text"
          placeholder="输入学号查询成绩"
        />
        <button class="link" type="button" @click="lookupResult">查询成绩</button>
      </div>
    </section>

    <!-- 答题 -->
    <template v-else-if="phase === 'answering' && current">
      <header class="bar">
        <div>
          <h1 class="bar__title">{{ info.title }}</h1>
          <p class="bar__meta">
            {{ session?.name }} · {{ session?.student_no }} · 已答 {{ answeredCount }} /
            {{ questions.length }}
          </p>
        </div>
        <p class="timer" :class="{ 'timer--urgent': isUrgent }">
          <template v-if="remainingMs > 0">剩余 {{ remainingLabel }}</template>
          <template v-else>不限时</template>
        </p>
      </header>

      <p class="proctor" :class="`proctor--${screenShare ?? 'pending'}`">
        <span class="proctor__dot" aria-hidden="true"></span>
        <span>监考进行中</span>
        <span class="proctor__sep">·</span>
        <span>屏幕共享：{{ screenShareLabel }}</span>
        <span class="proctor__sep">·</span>
        <span>抓拍 {{ snapshotsUsed }} / {{ snapshotLimit }}</span>
        <template v-if="tabHiddenCount > 0">
          <span class="proctor__sep">·</span>
          <span class="proctor__warn">切屏 {{ tabHiddenCount }} 次</span>
        </template>
        <template v-if="windowBlurCount > 0">
          <span class="proctor__sep">·</span>
          <span class="proctor__warn">失焦 {{ windowBlurCount }} 次</span>
        </template>
        <template v-if="duplicateTab">
          <span class="proctor__sep">·</span>
          <span class="proctor__warn">本场考试在另一个标签页也被打开了</span>
        </template>
        <!-- 全屏是「尽量争取」的约束：自动请求多半被浏览器策略拒掉（不在用户手势里），
             所以这里给考生一个自己点的入口 -->
        <button
          v-if="!fullscreen"
          class="link proctor__retry"
          type="button"
          @click="requestFullscreen"
        >
          进入全屏
        </button>
        <template v-if="!clientInfoSent">
          <span class="proctor__sep">·</span>
          <span>环境信息上报中…</span>
        </template>
        <button
          v-if="canRetryScreenShare"
          class="link proctor__retry"
          type="button"
          @click="requestScreenShare"
        >
          重新授权屏幕共享
        </button>
      </p>

      <p v-if="screenShare === 'denied' || screenShare === 'unsupported'" class="hint">
        未授权屏幕共享，监考将仅依赖切屏数据，不影响你继续答题。
      </p>

      <main class="card">
        <p class="card__meta">
          <span class="badge">{{ current.type_label }}</span>
          <span>第 {{ index + 1 }} / {{ questions.length }} 题</span>
          <span>{{ current.score }} 分</span>
          <span v-if="saving" class="saving">保存中…</span>
        </p>

        <h2 class="card__stem">{{ current.stem }}</h2>

        <div v-if="displayOptions.length" class="options">
          <button
            v-for="option in displayOptions"
            :key="option.key"
            class="option"
            :class="{ 'is-picked': selectedKeys.includes(option.key) }"
            type="button"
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
          placeholder="请输入作答"
          @input="commitCurrent"
        />

        <div class="actions">
          <button class="button" type="button" :disabled="index === 0" @click="go(-1)">
            上一题
          </button>
          <button
            class="button"
            type="button"
            :disabled="index >= questions.length - 1"
            @click="go(1)"
          >
            下一题
          </button>
          <button
            class="button button--primary"
            type="button"
            :disabled="busy"
            @click="doSubmit(false)"
          >
            提交答卷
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
            'is-answered': Boolean(answers[question.id]?.trim()),
          }"
          type="button"
          @click="jump(position)"
        >
          {{ position + 1 }}
        </button>
      </nav>
    </template>

    <!-- 已提交 / 成绩 -->
    <template v-else-if="phase === 'submitted'">
      <ExamResultPanel v-if="result" :result="result" />

      <section v-else class="card">
        <h1 class="card__title">答卷已提交</h1>
        <p class="card__meta">
          <template v-if="info.duration_min === null">感谢作答。</template>
          <template v-else>感谢作答，成绩将在评判完成后可查。</template>
        </p>
        <div class="lookup">
          <input
            v-model="resultStudentNo"
            class="input input--inline"
            type="text"
            placeholder="输入学号查询成绩"
          />
          <button class="link" type="button" @click="lookupResult">查询成绩</button>
        </div>
      </section>
    </template>
  </div>
</template>

<style scoped>
.exam {
  max-width: 46rem;
  margin: 0 auto;
  padding: 2.5rem 1.25rem 4rem;
}

.card {
  padding: 1.25rem;
}

.card__title {
  margin: 0 0 0.4rem;
  font-size: 1.375rem;
  font-weight: 600;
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

.consent {
  margin-bottom: 1.1rem;
  padding: 0.85rem 1rem;
  border: 1px solid var(--color-warn-soft);
  border-radius: var(--radius);
}

.consent__title {
  margin: 0 0 0.4rem;
  font-size: 0.875rem;
  font-weight: 600;
  color: var(--color-warn);
}

.consent__list {
  margin: 0;
  padding-left: 1.1rem;
  font-size: 0.8125rem;
  line-height: 1.8;
  color: var(--color-text-muted);
}

.field {
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
  margin-bottom: 0.85rem;
}

.field__label {
  font-size: 0.8125rem;
}

.input {
  width: 100%;
  padding: 0.55rem 0.7rem;
  font-size: 0.9375rem;
  line-height: 1.7;
  resize: vertical;
}

.input--inline {
  flex: 1;
  min-width: 10rem;
}

.confirm {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  margin-bottom: 1.1rem;
  font-size: 0.875rem;
  color: var(--color-text-muted);
}

.lookup {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  margin-top: 1.5rem;
  padding-top: 1rem;
  border-top: 1px solid var(--color-border-soft);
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

.timer {
  margin: 0;
  font-size: 1.125rem;
  font-variant-numeric: tabular-nums;
  color: var(--color-accent);
}

.timer--urgent {
  color: var(--color-danger);
}

.proctor {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.35rem;
  margin: 0 0 0.9rem;
  padding: 0.4rem 0.7rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.proctor__dot {
  width: 0.45rem;
  height: 0.45rem;
  border-radius: 50%;
  background: var(--color-text-muted);
}

.proctor--granted .proctor__dot {
  background: var(--color-ok);
}

.proctor--denied .proctor__dot,
.proctor--stopped .proctor__dot {
  background: var(--color-danger);
}

.proctor--unsupported .proctor__dot {
  background: var(--color-warn);
}

.proctor__sep {
  opacity: 0.5;
}

.proctor__warn {
  color: var(--color-warn);
}

.proctor__retry {
  margin-left: auto;
}

.hint {
  margin: 0 0 0.9rem;
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.saving {
  color: var(--color-warn);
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

.option__key {
  flex-shrink: 0;
  min-width: 1.25rem;
  color: var(--color-text-muted);
}

.option.is-picked {
  border-color: var(--color-accent);
  background: var(--color-accent-soft);
}

.actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.6rem;
  margin-top: 1.25rem;
}

.button {
  padding: 0.45rem 1rem;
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

.badge {
  padding: 0.05rem 0.45rem;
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

.dot.is-answered {
  border-color: var(--color-ok-soft);
  color: var(--color-ok);
}

.alert {
  margin: 0 0 1rem;
  padding: 0.6rem 0.8rem;
  font-size: 0.8125rem;
}

.ok {
  margin: 0 0 1rem;
  font-size: 0.8125rem;
  color: var(--color-ok);
}
</style>
