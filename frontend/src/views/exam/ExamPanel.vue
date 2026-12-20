<script setup lang="ts">
import QuestionShortcuts from './QuestionShortcuts.vue'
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
import { onBeforeRouteLeave } from 'vue-router'

import {
  fetchExamResult,
  saveExamAnswer,
  startExam,
  submitExam,
} from '../../api/exam'
import { ApiError, NETWORK_ERROR_CODE } from '../../api/client'
import type {
  ExamQuestion,
  ExamResult,
  QuestionOption,
  StartExamResult,
  TakeInfo,
} from '../../api/types'
import { EXAM_MODE, SCREEN_SHARE_LABELS } from '../../api/types'
import { useDialog } from '../../composables/useDialog'
import { useToast } from '../../composables/useToast'
import { useExamGuard } from '../../composables/useExamGuard'
import { requestDisplayMedia, SNAPSHOT_LIMIT, useProctor } from '../../composables/useProctor'
import ExamProctorBar from './ExamProctorBar.vue'
import ExamResultPanel from './ExamResultPanel.vue'

const props = defineProps<{ info: TakeInfo; token: string }>()

const dialog = useDialog()
const toast = useToast()

type Phase = 'entry' | 'answering' | 'submitted'

const SAVE_DEBOUNCE_MS = 800

const phase = ref<Phase>('entry')
const busy = ref(false)
const error = ref<string | null>(null)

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
const inFlightCount = ref(0)
const saving = computed(() => inFlightCount.value > 0)
/** 已修改但尚未成功同步到服务端的题号；切题/交卷前统一补发，防偶发失败静默丢分。 */
const dirtyIds = ref<Set<number>>(new Set())
const failedIds = ref<Set<number>>(new Set())
const online = ref(navigator.onLine)
const marked = ref(new Set<number>())
const questionCard = ref<HTMLElement | null>(null)
let submitting = false
let lastAutoRetryAt = 0

function onConnectionChange() {
  online.value = navigator.onLine
  if (online.value) {
    retryCount = 0
    retryNetwork()
  }
}

const networkFailures = new Set<number>()
let retryCount = 0
let retryTimer: number | undefined
let disposed = false

function retryNetwork() {
  window.clearTimeout(retryTimer)
  retryTimer = undefined
  if (!online.value || disposed || phase.value !== 'answering' || !networkFailures.size) return
  if (saving.value || busy.value || submitting) {
    scheduleRetry()
    return
  }
  retryCount++
  for (const id of networkFailures) void flushQuestion(id)
}

function scheduleRetry() {
  if (disposed || retryTimer !== undefined || !online.value || retryCount >= 3) return
  retryTimer = window.setTimeout(retryNetwork, 3000 * 2 ** retryCount)
}

function markKey(id: number) {
  return 'exam:marks:' + props.token + ':' + id
}

watch(phase, state => {
  if (state !== 'submitted' || !session.value) return
  window.clearTimeout(retryTimer)
  try { sessionStorage.removeItem(markKey(session.value.submission_id)) } catch { /* 存储不可用 */ }
})

// 提交后
const result = ref<ExamResult | null>(null)
const resultName = ref('')
const resultStudentNo = ref('')

/**
 * 本机时钟与服务端的偏移（毫秒，正数表示本机偏慢）。
 *
 * 倒计时一律用 `Date.now() + clockOffsetMs` 计算：考生设备时钟快 5 分钟时，
 * 用纯本地时间算出的剩余时间会瞬间为 0，进场即触发自动交卷（交白卷）。
 * 开考时由 `startExam` 返回的 `server_now` 初值，之后随监考心跳周期性校准。
 */
const clockOffsetMs = ref(0)

function syncServerClock(serverAt: string | null | undefined): void {
  if (!serverAt) return
  const serverNow = new Date(serverAt).getTime()
  if (Number.isNaN(serverNow)) return
  clockOffsetMs.value = serverNow - Date.now()
}

/** 按校准后的时间取「现在」。 */
function serverNowMs(): number {
  return Date.now() + clockOffsetMs.value
}

let countdownTimer: number | undefined
let saveTimer: number | undefined
/** 正在飞行中的保存请求；提交前必须等它们全部落地，否则会丢分。 */
const inFlight = new Set<Promise<void>>()
let revisions: Record<number, number> = {}
const pendingWrites = new Map<number, { value: string; seconds?: number; task: Promise<void> }>()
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
  flushPending: flushProctor,
  requestScreenShare,
  reportViolation,
} = useProctor({
  token: props.token,
  // 答卷凭证要等 start 接口返回才有，故用取值函数
  submissionToken: () => session.value?.submission_token ?? '',
  currentQuestionNo: () => (questions.value.length ? index.value + 1 : null),
  // 心跳带回服务端时间，周期性校准倒计时用的时钟偏移
  onServerTime: syncServerClock,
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
  let previous = target - serverNowMs()
  const tick = (): void => {
    remainingMs.value = Math.max(0, target - serverNowMs())
    for (const minutes of [1, 5]) {
      const threshold = minutes * 60000
      if (previous > threshold && remainingMs.value > 0 && remainingMs.value <= threshold) {
        toast.error('考试剩余时间不足 ' + minutes + ' 分钟，请检查作答和保存状态')
        break
      }
    }
    previous = remainingMs.value
    if (remainingMs.value === 0) {
      // 不提前 stopCountdown()：若自动交卷因偶发网络错误失败，保留定时重试（间隔 >= 5s）
      const now = Date.now()
      if (!submitting && phase.value === 'answering' && now - lastAutoRetryAt >= 5000) {
        lastAutoRetryAt = now
        void doSubmit(true)
      }
    }
  }
  tick()
  countdownTimer = window.setInterval(tick, 1000)
}

// ---------------- 入口 ----------------

async function begin(): Promise<void> {
  busy.value = true
  error.value = null
  // 在 try 之外声明：catch 里要拿它来停掉轨道
  let grantedStream: MediaStream | null = null
  try {
    // ⚠️ 屏幕共享必须在**用户手势里**发起，所以放在最前面 —— 一旦 await 过
    // `startExam`，浏览器就不再认这次点击，`getDisplayMedia` 会直接抛 NotAllowedError。
    // 考生在这里自己选要共享哪个屏幕 / 窗口 / 标签页；拒绝授权不阻断答题（规划书 11.5）。
    grantedStream = await requestDisplayMedia()

    const data = await startExam(props.token, {
      name: name.value.trim(),
      student_no: studentNo.value.trim(),
      consent: consent.value,
    })
    session.value = data
    try {
      const ids: unknown = JSON.parse(sessionStorage.getItem(markKey(data.submission_id)) ?? '[]')
      if (Array.isArray(ids)) marked.value = new Set(data.questions.filter(q => ids.includes(q.id)).map(q => q.id))
    } catch { /* 存储不可用不影响考试 */ }
    revisions = { ...data.saved_revisions }
    resultName.value = data.name
    resultStudentNo.value = data.student_no
    answers.value = { ...(data.saved_answers ?? {}) }
    // 回填已累计用时：服务端是**覆盖写**，不先回填就会把刷新前的时长冲掉
    timeSpent.value = { ...(data.saved_times ?? {}) }
    // 先校准时钟再开倒计时：否则设备时钟偏快时第一帧就判定「已超时」
    syncServerClock(data.server_now)
    phase.value = 'answering'
    // 刷新/断线重连后从**第一道未作答的题**开始，而不是一律回到第 1 题
    const firstUnanswered = questions.value.findIndex(
      (item) => !(answers.value[item.id] ?? '').trim(),
    )
    index.value = firstUnanswered >= 0 ? firstUnanswered : 0
    syncForm()
    // 开始为第一题计时
    questionEnteredAt = Date.now()
    startCountdown(data.deadline)
    // 把刚拿到的流交给监考，免得它再请求一次；流为空时标记 alreadyPrompted 避免二次弹窗
    void startProctor(grantedStream, { alreadyPrompted: true })
    // 尝试进入全屏。这里是 await 之后，已不在用户手势上下文里，浏览器多半会拒绝
    // ——拒绝了就静默降级，界面上另有「进入全屏」按钮让考生自己点。
    void requestFullscreen()
  } catch (err) {
    // 共享屏幕是在 startExam 之前拿到的。开考失败（名单不匹配、已交卷、网络）时
    // 必须把轨道停掉：否则浏览器顶部那条「正在共享屏幕」的红条会一直挂着，
    // 考生既不知道该怎么办也不敢关页面。
    stopStreamTracks(grantedStream)

    if (err instanceof ApiError && err.code === 33004) {
      // 已提交（含超时自动提交）：先回填查询凭据再进入查看成绩，避免结果页空白
      resultName.value = name.value.trim()
      resultStudentNo.value = studentNo.value.trim()
      toast.success(err.message)
      phase.value = 'submitted'
      await loadResult()
    } else {
      toast.error(err instanceof Error ? err.message : '无法开始考试')
    }
  } finally {
    busy.value = false
  }
}

/** 停掉屏幕共享流的所有轨道（浏览器据此收起「正在共享」提示）。 */
function stopStreamTracks(stream: MediaStream | null | undefined): void {
  stream?.getTracks().forEach((track) => track.stop())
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
  const nextDirty = new Set(dirtyIds.value)
  nextDirty.add(question.id)
  dirtyIds.value = nextDirty
  scheduleSave()
}

function scheduleSave(): void {
  cancelPendingSave()
  const targetId = current.value?.id
  if (targetId === undefined) return
  saveTimer = window.setTimeout(() => {
    saveTimer = undefined
    void flushQuestion(targetId)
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
 * 返回本次新增的秒数。
 */
function accumulateTime(): number {
  const question = current.value
  if (!question || !questionEnteredAt) return 0
  const elapsed = Math.round((Date.now() - questionEnteredAt) / 1000)
  questionEnteredAt = Date.now()
  if (elapsed > 0) {
    timeSpent.value = {
      ...timeSpent.value,
      [question.id]: (timeSpent.value[question.id] ?? 0) + elapsed,
    }
  }
  return elapsed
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

  const pending = pendingWrites.get(questionId)
  if (pending && pending.value === value && pending.seconds === seconds) return pending.task
  const revision = (revisions[questionId] ?? 0) + 1
  revisions[questionId] = revision
  const task = (async () => {
    inFlightCount.value += 1
    try {
      await saveExamAnswer(props.token, {
        submission_token: sessionData.submission_token,
        question_id: questionId,
        user_answer: value,
        revision,
        time_spent_sec: seconds,
      })
      if (revision !== revisions[questionId]) return
      // 仅当期间未被再次修改时才清除 dirty；同时移除失败标记
      if ((answers.value[questionId] ?? '') === value && dirtyIds.value.has(questionId)) {
        const nextDirty = new Set(dirtyIds.value)
        nextDirty.delete(questionId)
        dirtyIds.value = nextDirty
      }
      networkFailures.delete(questionId)
      if (!networkFailures.size) retryCount = 0
      if (failedIds.value.has(questionId)) {
        const nextFailed = new Set(failedIds.value)
        nextFailed.delete(questionId)
        failedIds.value = nextFailed
      }
    } catch (err) {
      if (err instanceof ApiError && err.code === 33004) {
        toast.success(err.message)
        stopCountdown()
        await stopProctor()
        phase.value = 'submitted'
        await loadResult()
        return
      }
      if (revision !== revisions[questionId] || (answers.value[questionId] ?? '') !== value) return
      if (err instanceof ApiError && err.code === NETWORK_ERROR_CODE &&
          (!err.status || err.status >= 500 || err.status === 408)) {
        networkFailures.add(questionId)
        scheduleRetry()
      } else networkFailures.delete(questionId)
      const firstFailure = !failedIds.value.has(questionId)
      const nextFailed = new Set(failedIds.value)
      nextFailed.add(questionId)
      failedIds.value = nextFailed
      if (firstFailure || !networkFailures.has(questionId)) toast.error(`${label}保存失败：${err instanceof Error ? err.message : '网络异常'}`)
    } finally {
      inFlightCount.value = Math.max(0, inFlightCount.value - 1)
    }
  })()

  inFlight.add(task)
  pendingWrites.set(questionId, { value, seconds, task })
  void task.finally(() => {
    inFlight.delete(task)
    if (pendingWrites.get(questionId)?.task === task) pendingWrites.delete(questionId)
  })
  return task
}

/** 上报指定题目的作答（仅当有未同步改动、曾失败、或刚有实质耗时时发送）。 */
function flushQuestion(questionId: number, forceIfAnswered = false): Promise<void> {
  const idx = questions.value.findIndex((item) => item.id === questionId)
  if (idx === -1) return Promise.resolve()

  const isCurrent = current.value?.id === questionId
  const elapsed = isCurrent ? accumulateTime() : 0
  const answer = answers.value[questionId] ?? ''
  const needsSync =
    dirtyIds.value.has(questionId) ||
    failedIds.value.has(questionId) ||
    (forceIfAnswered && Boolean(answer.trim()) && elapsed > 0)

  if (!needsSync) return Promise.resolve()

  return sendAnswer(questionId, answer, `第 ${idx + 1} 题`, timeSpent.value[questionId])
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
  cancelPendingSave()
  if (current.value) {
    void flushQuestion(current.value.id, true)
  }
  index.value = next
}

function jump(target: number): void {
  if (target < 0 || target >= questions.value.length || target === index.value) return
  cancelPendingSave()
  if (current.value) {
    void flushQuestion(current.value.id, true)
  }
  index.value = target
}

// ---------------- 提交 ----------------

function retryFailed() {
  if (saving.value || busy.value || !online.value) return
  window.clearTimeout(retryTimer)
  retryTimer = undefined
  retryCount = 0
  for (const id of failedIds.value) void flushQuestion(id)
}

async function syncAllPendingAnswers(): Promise<void> {
  const pending = new Set<number>([...dirtyIds.value, ...failedIds.value])
  if (current.value) pending.add(current.value.id)
  await Promise.all(Array.from(pending, (qid) => flushQuestion(qid, true)))
  await waitForSaves()
}

async function doSubmit(auto = false): Promise<void> {
  const sessionData = session.value
  if (!sessionData || submitting || phase.value === 'submitted') return

  if (!auto) {
    const unanswered = questions.value.length - answeredCount.value
    const hint = `共 ${questions.value.length} 题，已答 ${answeredCount.value} 题，未答 ${unanswered} 题，标记 ${marked.value.size} 题。`
    if (
      !(await dialog.confirm({ title: '提交答卷？', message: `${hint}提交后不能修改。`, confirmText: '提交' }))
    ) {
      return
    }
    // 确认弹窗期间倒计时可能已经自动交卷
    if (submitting || phase.value !== 'answering') return
  }

  submitting = true
  busy.value = true
  error.value = null

  try {
    // 取消防抖并补发当前题及所有此前失败/未同步的题目，避免静默丢分
    cancelPendingSave()
    await syncAllPendingAnswers()
    if (phase.value !== 'answering') return

    if (!auto && failedIds.value.size > 0) {
      const stillSubmit = await dialog.confirm({
        title: `仍有 ${failedIds.value.size} 题未能同步保存`,
        message: '继续提交可能导致这几题沿用旧答案或空白；建议取消后重试保存再交卷。',
        tone: 'danger',
        confirmText: '仍然提交',
        cancelText: '返回重试',
      })
      if (!stillSubmit) return
    }

    // 只把待发事件送出去（不撞「答卷已提交」），但**先不停**倒计时与监考：
    // 提交请求一旦失败，考生还停在答题界面，倒计时停了就再也不会自动交卷，
    // 监考停了还要重新授权共享屏幕——而这个授权必须来自用户手势，回不来。
    await flushProctor()
    await submitExam(props.token, sessionData.submission_token)
    stopCountdown()
    await stopProctor()
    toast.success(auto ? '已超时，系统自动提交了答卷' : '答卷已提交')
    phase.value = 'submitted'
    await loadResult()
  } catch (err) {
    if (err instanceof ApiError && err.code === 33004) {
      stopCountdown()
      await stopProctor()
      phase.value = 'submitted'
      await loadResult()
    } else {
      // 失败：倒计时与监考仍在跑，考生可以再点一次提交
      toast.error(err instanceof Error ? err.message : '提交失败，请重试')
    }
  } finally {
    busy.value = false
    submitting = false
  }
}

// ---------------- 成绩 ----------------

async function loadResult(): Promise<boolean> {
  const no = resultStudentNo.value.trim()
  const studentName = resultName.value.trim()
  if (!no || !studentName) return false
  error.value = null
  try {
    result.value = await fetchExamResult(props.token, no, studentName)
    return true
  } catch (err) {
    result.value = null
    if (err instanceof ApiError && err.code === 33006) {
      // 尚未提交（答卷还在进行中），不是错误，但要明确告诉用户原因
      error.value = '你的答卷还没有提交，暂时没有成绩。'
    } else if (err instanceof ApiError && err.code === 33002) {
      error.value = err.message || '未找到匹配的考生或暂无可查询成绩'
    } else {
      toast.error(err instanceof Error ? err.message : '成绩查询失败')
    }
    return false
  }
}

/**
 * 入口页的「查询成绩」。
 *
 * 早期实现只把结果塞进 `result`，但模板只在 `phase === 'submitted'` 时渲染成绩，
 * 于是点完「查询成绩」页面毫无变化——看起来像按钮坏了。
 */
async function lookupResult(): Promise<void> {
  if (!resultName.value.trim() || !resultStudentNo.value.trim()) {
    error.value = '请输入姓名和学号'
    return
  }
  busy.value = true
  try {
    if (await loadResult()) {
      phase.value = 'submitted'
    }
  } finally {
    busy.value = false
  }
}

/**
 * 答题期间拦住误关闭 / 误刷新。
 *
 * 浏览器不允许自定义文案，弹的是统一那句「离开此网站？」，但对考生来说
 * 那一下停顿足够让他意识到「还在考试」。提交完成后自动失效。
 */
function onBeforeUnload(event: BeforeUnloadEvent): void {
  if (phase.value !== 'answering') return
  event.preventDefault()
  event.returnValue = ''
}

onMounted(() => {
  resultName.value = ''
  resultStudentNo.value = ''
  window.addEventListener('online', onConnectionChange)
  window.addEventListener('offline', onConnectionChange)
  window.addEventListener('beforeunload', onBeforeUnload)
})

onUnmounted(() => {
  disposed = true
  window.clearTimeout(retryTimer)
  window.removeEventListener('online', onConnectionChange)
  window.removeEventListener('offline', onConnectionChange)
  window.removeEventListener('beforeunload', onBeforeUnload)
  stopCountdown()
  cancelPendingSave()
})

onBeforeRouteLeave(async () => {
  if (phase.value !== 'answering') return true
  const leave = await dialog.confirm({
    title: '正在进行考试，确定离开？',
    message: '离开页面不会自动交卷，建议先完成作答并提交。',
    tone: 'danger',
    confirmText: '仍然离开',
    cancelText: '继续考试',
  })
  if (leave) {
    stopCountdown()
    await stopProctor()
  }
  return leave
})

watch(index, () => {
  syncForm()
  // 切到新题：重新起算计时（离开的那题已在 flushQuestion 里结算过）
  questionEnteredAt = Date.now()
})
function toggleMark(id: number) {
  if (marked.value.has(id)) marked.value.delete(id)
  else marked.value.add(id)
  if (session.value) {
    try { sessionStorage.setItem(markKey(session.value.submission_id), JSON.stringify([...marked.value])) }
    catch { /* 仍可在本页使用标记 */ }
  }
}

watch(index, () => {
  const card = questionCard.value
  if (card && card.getBoundingClientRect().top < 0) card.scrollIntoView({ block: 'start' })
}, { flush: 'post' })
</script>

<template>
  <div class="exam">
    <p v-if="error" class="alert">{{ error }}</p>

    <!-- 入口 -->
    <section v-if="phase === 'entry'" class="card">
      <h1 class="card__title">{{ info.title }}</h1>
      <p class="card__meta">
        {{ info.mode_label }} · 共 {{ info.question_count }} 题
        <template v-if="info.duration_min">· 限时 {{ info.duration_min }} 分钟</template>
      </p>

      <!-- 考试已结束：保留查分入口，而不是把整页变成 404 -->
      <template v-if="info.ended">
        <p class="ended">
          这场考试已经结束，不能再作答。已提交的考生仍可凭姓名与学号查询本人成绩与评语。
        </p>
      </template>

      <template v-else>
        <div class="consent">
          <p class="consent__title">知情同意</p>
          <ol class="consent__list">
            <li>本次考试将记录页面切换、窗口失焦等行为。</li>
            <li>
              点击「开始答题」后会<strong>立即</strong>请求屏幕共享权限，由你自己选择共享哪个
              屏幕 / 窗口 / 标签页；随后按随机间隔截取屏幕内容用于监考。拒绝授权仍可答题，
              但会记录为异常。
            </li>
            <li>将采集 IP、浏览器、操作系统等环境信息。</li>
            <li>截屏仅用于本次考试监考，考试结束后按策略自动删除。</li>
          </ol>
        </div>

        <form @submit.prevent="begin">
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
              class="button button--sm button--primary"
              type="submit"
              :disabled="busy || !consent || !name.trim() || !studentNo.trim()"
            >
              {{ busy ? '校验中…' : '开始答题' }}
            </button>
          </div>
        </form>
      </template>

      <form class="lookup" @submit.prevent="lookupResult">
        <span class="field__label">已交卷？</span>
        <input
          v-model="resultName"
          class="input input--inline"
          type="text"
          maxlength="64"
          placeholder="输入姓名"
        />
        <input
          v-model="resultStudentNo"
          class="input input--inline"
          type="text"
          maxlength="64"
          placeholder="输入学号"
        />
        <button class="link" type="submit" :disabled="busy">查询成绩</button>
      </form>
    </section>

    <!-- 答题：无题空态 -->
    <section v-else-if="phase === 'answering' && !questions.length" class="card">
      <h1 class="card__title">{{ info.title }}</h1>
      <p class="ended">这场考试暂无可作答的题目，请联系出题人确认。</p>
      <div class="actions">
        <button class="button button--sm button--primary" type="button" :disabled="busy" @click="doSubmit(false)">
          提交答卷
        </button>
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
          <template v-if="session?.deadline">剩余 {{ remainingLabel }}</template>
          <template v-else>不限时</template>
        </p>
      </header>

      <ExamProctorBar
        :screen-share="screenShare"
        :screen-share-label="screenShareLabel"
        :snapshots-used="snapshotsUsed"
        :snapshot-limit="snapshotLimit"
        :tab-hidden-count="tabHiddenCount"
        :window-blur-count="windowBlurCount"
        :client-info-sent="clientInfoSent"
        :duplicate-tab="duplicateTab"
        :fullscreen="fullscreen"
        :can-retry-screen-share="canRetryScreenShare"
        @retry-screen-share="requestScreenShare"
        @request-fullscreen="requestFullscreen"
      />

      <p v-if="screenShare === 'denied' || screenShare === 'unsupported'" class="hint">
        未授权屏幕共享，监考将仅依赖切屏数据，不影响你继续答题。
      </p>

      <div class="sync" role="status">
        <span :class="{ problem: !online }">{{ online ? '网络在线' : '已离线，请检查网络' }}</span>
        <span v-if="saving">正在保存…</span>
        <span v-else-if="failedIds.size" class="problem">{{ failedIds.size }} 题保存失败</span>
        <span v-else-if="dirtyIds.size">{{ dirtyIds.size }} 题待保存</span>
        <span v-else>{{ answeredCount ? '答案已保存' : '暂无作答' }}</span>
        <button v-if="failedIds.size" type="button" class="link" :disabled="!online || saving || busy"
          @click="retryFailed">重试保存</button>
      </div>

      <main class="card" ref="questionCard" :inert="busy" :aria-busy="busy">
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
          aria-label="作答内容" placeholder="请输入作答"
          @input="commitCurrent"
        />

        <div class="actions question-actions">
          <button class="button button--sm" type="button" :disabled="index === 0" @click="go(-1)">
            上一题
          </button>
          <button
            class="button button--sm"
            type="button"
            :disabled="index >= questions.length - 1"
            @click="go(1)"
          >
            下一题
          </button>
          <button
            class="button button--sm button--primary"
            type="button"
            :disabled="busy"
            @click="doSubmit(false)"
          >
            提交答卷
          </button>
        </div>
      </main>

      <QuestionShortcuts :questions="questions" :index="index" :answers="answers" :marked="marked" :inert="busy" @jump="jump" />
      <p class="question-key">题号 · 绿色已答 · 红色保存失败 · ★ 已标记 {{ marked.size }}</p>
      <nav class="dots" aria-label="题目导航" :inert="busy">
        <button
          v-for="(question, position) in questions"
          :key="question.id"
          class="dot"
          :class="{
            'is-answered': Boolean(answers[question.id]?.trim()),
            'is-error': failedIds.has(question.id),
            'is-marked': marked.has(question.id),
            'is-current': position === index,
          }"
          :aria-current="position === index ? 'step' : undefined"
          type="button"
          :aria-label="`第 ${position + 1} 题，${answers[question.id]?.trim() ? '已答' : '未答'}${marked.has(question.id) ? '，已标记' : ''}${failedIds.has(question.id) ? '，保存失败' : ''}`"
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
        <form class="lookup" @submit.prevent="lookupResult">
          <input
            v-model="resultName"
            class="input input--inline"
            type="text"
            maxlength="64"
            placeholder="输入姓名"
          />
          <input
            v-model="resultStudentNo"
            class="input input--inline"
            type="text"
            maxlength="64"
            placeholder="输入学号"
          />
          <button class="link" type="submit" :disabled="busy">
            {{ busy ? '查询中…' : '查询成绩' }}
          </button>
        </form>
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
  white-space: pre-wrap;
}

.consent {
  margin-bottom: 1.1rem;
  padding: 0.85rem 1rem;
  border: 1px solid var(--color-warn-soft);
  border-radius: var(--radius);
}

/* 考试已结束的提示条 */
.ended {
  margin: 0 0 1.1rem;
  padding: 0.85rem 1rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius);
  background: var(--color-surface-soft);
  font-size: var(--text-sm);
  line-height: 1.8;
  color: var(--color-text-muted);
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

.hint {
  margin: 0 0 0.9rem;
  font-size: 0.75rem;
  color: var(--color-text-muted);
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

.dot.is-answered {
  border-color: var(--color-ok-soft);
  color: var(--color-ok);
}

.dot.is-error {
  border-color: var(--color-danger-soft);
  color: var(--color-danger);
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

.ok {
  margin: 0 0 1rem;
  font-size: 0.8125rem;
  color: var(--color-ok);
}
.sync {
  position: sticky;
  top: 0;
  z-index: 1;
  padding-block: var(--space-2);
  background: var(--color-canvas);
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--space-2);
  font-size: var(--text-sm);
  color: var(--color-text-secondary);
  margin: var(--space-3) 0;
}
.problem { color: var(--color-danger); }
.dot.is-answered { background: var(--color-ok-bg); }
.dot.is-error { background: var(--color-danger-bg); }
</style>
