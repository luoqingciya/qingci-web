<script setup lang="ts">
/**
 * 考试详情（规划书 11.2 / 11.3）：题目导入与管理、token 分享。
 */
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { onBeforeRouteLeave, useRoute } from 'vue-router'

import {
  QUESTION_TEMPLATE_JSON,
  QUESTION_TEMPLATE_XLSX,
  createExamQuestion,
  deleteExamQuestion,
  fetchExam,
  fetchExamQuestions,
  importQuestions,
  importQuestionsFile,
  regenerateExamToken,
  updateExam,
  updateExamQuestion,
} from '../../api/exam'
import {
  EXAM_MODE,
  EXAM_STATUS,
  QUESTION_TYPE_LABELS,
  type Exam,
  type ExamQuestion,
  type QuestionWritePayload,
} from '../../api/types'
import AdminNav from '../../components/AdminNav.vue'
import ContentPage from '../../components/ContentPage.vue'
import DateTimeField from '../../components/DateTimeField.vue'
import FileUploader from '../../components/FileUploader.vue'
import PageState from '../../components/PageState.vue'
import SelectField from '../../components/SelectField.vue'
import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
import { toLocalInput } from '../../utils/format'
import { areaPath, areaUrl } from '../../utils/nav'
import { useToast } from '../../composables/useToast'

const route = useRoute()
const toast = useToast()

const dialog = useDialog()

const examId = computed(() => Number(route.params.id))

const exam = ref<Exam | null>(null)
const questions = ref<ExamQuestion[]>([])
const loading = ref(true)
const busy = ref(false)
const error = ref<string | null>(null)
const jsonText = ref('')
const replaceOnImport = ref(false)
const copied = ref(false)
const regenerating = ref(false)
const expanded = ref<number | null>(null)

const shareLink = computed(() =>
  exam.value ? areaUrl('exam', `/${exam.value.token}`) : '',
)
const isPractice = computed(() => exam.value?.mode === EXAM_MODE.PRACTICE)

// ---------------- 考试设置（限时 / 起止 / 及格线） ----------------
//
// 后端早就有这四个字段，后台却一直没有填写入口——通过后台建出的考试
// 永远不限时、不设起止、按满分 60% 算及格。这里把它们补齐。
//
// 值用字符串保存：空字符串表示「不限制」，避免 `null` / `0` / `''` 三态混淆；
// 时间在提交时统一转成 UTC（`new Date(local).toISOString()`）。
const settings = ref({
  durationMin: '',
  startLocal: '',
  endLocal: '',
  passScore: '',
})
const savingSettings = ref(false)
const settingsDirty = ref(false)
let hydratingSettings = false

function syncSettingsForm(detail: Exam): void {
  hydratingSettings = true
  try {
    settings.value = {
      durationMin: detail.duration_min == null ? '' : String(detail.duration_min),
      startLocal: toLocalInput(detail.start_at),
      endLocal: toLocalInput(detail.end_at),
      passScore: detail.pass_score == null ? '' : String(detail.pass_score),
    }
    settingsDirty.value = false
  } finally {
    hydratingSettings = false
  }
}

/** 空串 → null（表示不限制）；非数字返回 `NaN` 由调用方报错。 */
function numberOrNull(raw: string): number | null {
  const trimmed = raw.trim()
  if (!trimmed) return null
  const value = Number(trimmed)
  return Number.isFinite(value) ? value : NaN
}

async function saveSettings(): Promise<void> {
  if (!exam.value) return
  const duration = numberOrNull(settings.value.durationMin)
  const passScore = numberOrNull(settings.value.passScore)
  if (Number.isNaN(duration) || (duration !== null && (duration < 1 || duration > 1440))) {
    const msg = '限时需在 1–1440 分钟之间，或留空表示不限时'
    error.value = msg
    toast.error(msg)
    return
  }
  if (Number.isNaN(passScore) || (passScore !== null && passScore < 0)) {
    const msg = '及格线不能为负数，或留空按满分 60% 计算'
    error.value = msg
    toast.error(msg)
    return
  }
  if (
    settings.value.startLocal &&
    settings.value.endLocal &&
    new Date(settings.value.startLocal).getTime() >= new Date(settings.value.endLocal).getTime()
  ) {
    const msg = '截止时间必须晚于开考时间'
    error.value = msg
    toast.error(msg)
    return
  }

  savingSettings.value = true
  error.value = null
  try {
    const updated = await updateExam(exam.value.id, {
      duration_min: duration,
      start_at: settings.value.startLocal
        ? new Date(settings.value.startLocal).toISOString()
        : null,
      end_at: settings.value.endLocal ? new Date(settings.value.endLocal).toISOString() : null,
      pass_score: passScore,
    })
    exam.value = updated
    syncSettingsForm(updated)
    toast.success('考试设置已保存')
  } catch (err) {
    const msg = err instanceof Error ? err.message : '保存失败'
    error.value = msg
    toast.error(msg)
  } finally {
    savingSettings.value = false
  }
}

// ---------------- 单题编辑 ----------------
//
// 做成一屏内的行内编辑器而不是弹窗：题干 + 选项 + 答案 + 解析 + 知识点
// 是一张长表单，塞进对话框后要来回滚动，还不如就地展开。

const QUESTION_TYPES = Object.entries(QUESTION_TYPE_LABELS).map(([value, label]) => ({
  value: Number(value),
  label,
}))

const editorOpen = ref(false)
/** 正在编辑的题目 id；`null` 表示新建。 */
const editingId = ref<number | null>(null)
const savingQuestion = ref(false)
const editorDirty = ref(false)
let hydratingEditor = false
const editorRef = ref<HTMLElement | null>(null)
const stemInputRef = ref<HTMLTextAreaElement | null>(null)
const editor = ref({
  type: 1,
  stem: '',
  options: [] as { key: string; text: string }[],
  answer: '',
  analysis: '',
  score: '5',
  tags: '',
})

/** 只有单选 / 多选需要选项；判断用「对 / 错」，其余按主观题录入。 */
const needsOptions = computed(() => [1, 2].includes(editor.value.type))

function blankOptions(): { key: string; text: string }[] {
  return [
    { key: 'A', text: '' },
    { key: 'B', text: '' },
  ]
}

async function confirmDiscardEditorIfNeeded(): Promise<boolean> {
  if (!editorOpen.value || !editorDirty.value) return true
  return dialog.confirm({
    title: '放弃当前未保存的题目修改？',
    message: '切换或关闭编辑器将丢失当前尚未保存的题目内容。',
    confirmText: '放弃并继续',
    cancelText: '继续编辑',
  })
}

async function focusEditor(): Promise<void> {
  await nextTick()
  editorRef.value?.scrollIntoView({ behavior: 'smooth', block: 'nearest' })
  stemInputRef.value?.focus()
}

async function openCreate(): Promise<void> {
  if (!(await confirmDiscardEditorIfNeeded())) return
  hydratingEditor = true
  try {
    editingId.value = null
    editor.value = {
      type: 1,
      stem: '',
      options: blankOptions(),
      answer: '',
      analysis: '',
      score: '5',
      tags: '',
    }
    editorOpen.value = true
    editorDirty.value = false
    error.value = null
  } finally {
    hydratingEditor = false
  }
  await focusEditor()
}

async function openEdit(question: ExamQuestion): Promise<void> {
  if (editorOpen.value && editingId.value === question.id) {
    await focusEditor()
    return
  }
  if (!(await confirmDiscardEditorIfNeeded())) return
  hydratingEditor = true
  try {
    editingId.value = question.id
    editor.value = {
      type: question.type,
      stem: question.stem,
      options: question.options.length
        ? question.options.map((option) => ({ key: option.key, text: option.text }))
        : blankOptions(),
      answer: question.answer ?? '',
      analysis: question.analysis ?? '',
      score: String(question.score ?? 0),
      tags: question.knowledge_tags.join('、'),
    }
    editorOpen.value = true
    editorDirty.value = false
    error.value = null
  } finally {
    hydratingEditor = false
  }
  await focusEditor()
}

function forceCloseEditor(): void {
  editorOpen.value = false
  editingId.value = null
  editorDirty.value = false
}

async function closeEditor(): Promise<void> {
  if (!(await confirmDiscardEditorIfNeeded())) return
  forceCloseEditor()
}

/** 切换题型时重置选项：多选 ↔ 单选可以保留，判断 / 主观题不需要选项。 */
function onTypeChange(): void {
  if (needsOptions.value) {
    if (editor.value.options.length < 2) editor.value.options = blankOptions()
    editor.value.answer = ''
  } else if (editor.value.type === 3) {
    editor.value.options = []
    editor.value.answer = '对'
  } else {
    editor.value.options = []
    editor.value.answer = ''
  }
}

/** SelectField 的 `update:modelValue` 是 `string | number | null`，这里收窄归一。 */
function onTypeSelect(value: string | number | null): void {
  editor.value.type = Number(value) || 1
  onTypeChange()
}

function addOption(): void {
  const index = editor.value.options.length
  if (index >= 8) return
  editor.value.options.push({ key: String.fromCharCode(65 + index), text: '' })
}

function removeOption(index: number): void {
  if (editor.value.options.length <= 2) return
  const removedKey = editor.value.options[index]?.key
  editor.value.options.splice(index, 1)
  // 重新编号：删掉 B 之后原来的 C 要变成 B，并同步修正 answer 字母
  const keyMap = new Map<string, string>()
  editor.value.options = editor.value.options.map((option, position) => {
    const nextKey = String.fromCharCode(65 + position)
    if (option.key !== removedKey) keyMap.set(option.key, nextKey)
    return { key: nextKey, text: option.text }
  })
  if (editor.value.answer.trim()) {
    const updatedKeys = editor.value.answer
      .toUpperCase()
      .split(/[,，\s]+/)
      .filter(Boolean)
      .map((k) => keyMap.get(k))
      .filter((k): k is string => Boolean(k))
    editor.value.answer = updatedKeys.join(',')
  }
}

function validateEditor(): string | null {
  if (!editor.value.stem.trim()) return '题干不能为空'
  const score = Number(editor.value.score)
  if (!Number.isFinite(score) || score < 0) return '分值必须是非负数字'
  if (needsOptions.value) {
    const filled = editor.value.options.filter((option) => option.text.trim())
    if (filled.length < 2) return '选择题至少需要 2 个有内容的选项'
    if (!editor.value.answer.trim()) return '请填写正确答案（如 A 或 A,C）'
    const keys = new Set(filled.map((option) => option.key))
    const picked = editor.value.answer
      .toUpperCase()
      .split(/[,，\s]+/)
      .filter(Boolean)
    const unknown = picked.filter((key) => !keys.has(key))
    if (unknown.length) return `答案里的 ${unknown.join('、')} 不在已填写的选项中`
  }
  if (editor.value.type === 3 && !['对', '错'].includes(editor.value.answer.trim())) {
    return '判断题答案只能是「对」或「错」'
  }
  return null
}

async function saveQuestion(): Promise<void> {
  if (!exam.value) return
  const problem = validateEditor()
  if (problem) {
    error.value = problem
    toast.error(problem)
    return
  }

  const payload: QuestionWritePayload = {
    type: editor.value.type,
    stem: editor.value.stem.trim(),
    options: needsOptions.value
      ? editor.value.options
          .filter((option) => option.text.trim())
          .map((option) => ({ key: option.key, text: option.text.trim() }))
      : [],
    answer: editor.value.answer.trim() || null,
    analysis: editor.value.analysis.trim() || null,
    knowledge_tags: editor.value.tags
      .split(/[,，、\s]+/)
      .map((tag) => tag.trim())
      .filter(Boolean),
    score: Number(editor.value.score),
  }

  savingQuestion.value = true
  error.value = null
  try {
    if (editingId.value === null) {
      await createExamQuestion(exam.value.id, payload)
      toast.success('题目已新增')
    } else {
      await updateExamQuestion(exam.value.id, editingId.value, payload)
      toast.success('题目已更新')
    }
    await refreshQuestions()
    forceCloseEditor()
  } catch (err) {
    // 已有答卷时改答案/分值会被后端拒绝（33006），把原因原样展示
    const msg = err instanceof Error ? err.message : '保存失败'
    error.value = msg
    toast.error(msg)
  } finally {
    savingQuestion.value = false
  }
}

async function refreshQuestions(): Promise<void> {
  questions.value = await fetchExamQuestions(examId.value)
}

/** 重新生成考生入口 token：旧链接立即失效（存量短 token 换链 / 链接泄漏轮换用）。 */
async function regenerate(): Promise<void> {
  const confirmed = await dialog.confirm({
    title: '重新生成链接',
    message: '旧链接立即失效，之前分发给考生的链接将无法访问。确定重新生成吗？',
    confirmText: '重新生成',
    tone: 'danger',
  })
  if (!confirmed) return
  regenerating.value = true
  error.value = null
  try {
    const { token } = await regenerateExamToken(examId.value)
    if (exam.value) exam.value = { ...exam.value, token }
    copied.value = false
    toast.success('已生成新链接，旧链接已失效')
  } catch (err) {
    error.value = err instanceof Error ? err.message : '生成失败'
  } finally {
    regenerating.value = false
  }
}

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    const [detail, list] = await Promise.all([
      fetchExam(examId.value),
      fetchExamQuestions(examId.value),
    ])
    exam.value = detail
    questions.value = list
    syncSettingsForm(detail)
  } catch (err) {
    error.value = err instanceof Error ? err.message : '加载失败'
  } finally {
    loading.value = false
  }
}

async function toggleStatus(): Promise<void> {
  if (!exam.value) return
  busy.value = true
  error.value = null
  try {
    const next =
      exam.value.status === EXAM_STATUS.RUNNING
        ? EXAM_STATUS.FINISHED
        : EXAM_STATUS.RUNNING
    exam.value = await updateExam(exam.value.id, { status: next })
    toast.success(next === EXAM_STATUS.RUNNING ? '已开放' : '已结束')
  } catch (err) {
    error.value = err instanceof Error ? err.message : '操作失败'
  } finally {
    busy.value = false
  }
}

async function renameExam(): Promise<void> {
  if (!exam.value) return
  const title = await dialog.promptOne({
    title: '修改考试名称',
    label: '考试名称',
    value: exam.value.title,
    confirmText: '保存',
  })
  if (!title?.trim() || title === exam.value.title) return
  busy.value = true
  try {
    exam.value = await updateExam(exam.value.id, { title: title.trim() })
    toast.success('已更新')
  } catch (err) {
    error.value = err instanceof Error ? err.message : '更新失败'
  } finally {
    busy.value = false
  }
}

async function confirmReplaceIfNeeded(): Promise<boolean> {
  if (!replaceOnImport.value || questions.value.length === 0) return true
  return dialog.confirm({
    title: '清空已有题目并导入？',
    message: `当前勾选了「先清空已有题目」，确认后现有的 ${questions.value.length} 道题目会被全部替换，此操作不可撤销。`,
    tone: 'danger',
    confirmText: '清空并导入',
    cancelText: '取消',
  })
}

async function importFromText(): Promise<void> {
  if (!jsonText.value.trim() || busy.value) return
  error.value = null

  let parsed: unknown
  try {
    parsed = JSON.parse(jsonText.value)
  } catch (err) {
    const msg = `JSON 格式错误：${err instanceof Error ? err.message : ''}`
    error.value = msg
    toast.error(msg)
    return
  }
  // 允许直接粘贴数组，或 {"questions": [...]}
  const list = Array.isArray(parsed)
    ? parsed
    : (parsed as { questions?: unknown[] })?.questions
  if (!Array.isArray(list)) {
    const msg = 'JSON 顶层应为数组，或含 questions 数组的对象'
    error.value = msg
    toast.error(msg)
    return
  }

  if (!(await confirmReplaceIfNeeded())) return

  busy.value = true
  try {
    const result = await importQuestions(examId.value, list, replaceOnImport.value)
    toast.success(`已导入 ${result.imported} 题，当前共 ${result.total} 题`)
    jsonText.value = ''
    replaceOnImport.value = false
    await refreshQuestions()
  } catch (err) {
    const msg = err instanceof Error ? err.message : '导入失败'
    error.value = msg
    toast.error(msg)
  } finally {
    busy.value = false
  }
}

async function importFromFile(files: File[]): Promise<void> {
  const file = files[0]
  if (!file || busy.value) return
  if (!(await confirmReplaceIfNeeded())) return

  busy.value = true
  error.value = null
  try {
    const result = await importQuestionsFile(examId.value, file, replaceOnImport.value)
    toast.success(`已导入 ${result.imported} 题，当前共 ${result.total} 题`)
    replaceOnImport.value = false
    await refreshQuestions()
  } catch (err) {
    const msg = err instanceof Error ? err.message : '导入失败'
    error.value = msg
    toast.error(msg)
  } finally {
    busy.value = false
  }
}

async function removeQuestion(question: ExamQuestion): Promise<void> {
  if (
    !(await dialog.confirm({
      title: `删除第 ${question.order_no} 题？`,
      tone: 'danger',
      confirmText: '删除',
    }))
  ) {
    return
  }
  busy.value = true
  try {
    await deleteExamQuestion(examId.value, question.id)
    if (editingId.value === question.id) forceCloseEditor()
    await refreshQuestions()
    toast.success('已删除题目')
  } catch (err) {
    const msg = err instanceof Error ? err.message : '删除失败'
    error.value = msg
    toast.error(msg)
  } finally {
    busy.value = false
  }
}

async function copyShare(): Promise<void> {
  try {
    await navigator.clipboard.writeText(shareLink.value)
    copied.value = true
    window.setTimeout(() => (copied.value = false), 1500)
  } catch {
    toast.error('复制失败，请手动复制')
  }
}

const hasAnyUnsaved = computed(
  () => settingsDirty.value || (editorOpen.value && editorDirty.value) || Boolean(jsonText.value.trim()),
)

function beforeUnload(event: BeforeUnloadEvent): void {
  if (!hasAnyUnsaved.value) return
  event.preventDefault()
  event.returnValue = ''
}

watch(
  settings,
  () => {
    if (!hydratingSettings && !loading.value) settingsDirty.value = true
  },
  { deep: true, flush: 'sync' },
)

watch(
  editor,
  () => {
    if (!hydratingEditor && editorOpen.value) editorDirty.value = true
  },
  { deep: true, flush: 'sync' },
)

onMounted(() => {
  setPageMeta({ title: '考试详情' })
  window.addEventListener('beforeunload', beforeUnload)
  void load()
})

onUnmounted(() => {
  window.removeEventListener('beforeunload', beforeUnload)
})

onBeforeRouteLeave(async () => {
  if (!hasAnyUnsaved.value) return true
  return dialog.confirm({
    title: '有未保存的修改',
    message: '考试设置、题目编辑或待导入 JSON 尚未保存，离开后将丢失。',
    tone: 'danger',
    confirmText: '放弃并离开',
    cancelText: '留在此页',
  })
})
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <PageState v-if="loading" kind="loading" title="正在加载考试详情" />
    <PageState
      v-else-if="!exam"
      kind="error"
      title="无法加载考试"
      :description="error || '考试不存在'"
      action-label="重试"
      @action="load"
    />

    <template v-else>
      <div class="head">
        <div class="head__main">
          <h1 class="title">{{ exam.title }}</h1>
          <p class="meta">
            <span class="badge" :class="`badge--${exam.mode}`">
              {{ isPractice ? '刷题' : '考试' }}
            </span>
            <span class="badge" :class="{ 'badge--on': exam.status === EXAM_STATUS.RUNNING }">
              {{
                exam.status === EXAM_STATUS.RUNNING
                  ? '进行中'
                  : exam.status === EXAM_STATUS.FINISHED
                    ? '已结束'
                    : '未发布'
              }}
            </span>
            <span>{{ questions.length }} 题</span>
          </p>
        </div>
        <div class="head__actions">
          <button class="button" type="button" :disabled="busy" @click="renameExam">
            改名称
          </button>
          <button class="button button--primary" type="button" :disabled="busy" @click="toggleStatus">
            {{ exam.status === EXAM_STATUS.RUNNING ? '结束' : '开放' }}
          </button>
          <RouterLink class="button" :to="areaPath('admin', '/exams')">返回列表</RouterLink>
        </div>
      </div>

      <!-- 子页面导航。
           改版前「考生名单 / 成绩与评判 / 实时监控 / 统计分析 / 导出」五个入口
           和「改名称 / 结束 / 返回列表」挤在同一排，八个按钮视觉权重相同——
           但它们中五个是**页面跳转**，三个是**动作**。 -->
      <nav v-if="!isPractice" class="subnav">
        <span class="subnav__item is-active">题目</span>
        <RouterLink class="subnav__item" :to="areaPath('admin', `/exams/${examId}/participants`)">
          考生名单
        </RouterLink>
        <RouterLink class="subnav__item" :to="areaPath('admin', `/exams/${examId}/submissions`)">
          成绩与评判
        </RouterLink>
        <RouterLink class="subnav__item" :to="areaPath('admin', `/exams/${examId}/monitor`)">
          实时监控
        </RouterLink>
        <RouterLink class="subnav__item" :to="areaPath('admin', `/exams/${examId}/stats`)">
          统计分析
        </RouterLink>
        <RouterLink class="subnav__item" :to="areaPath('admin', `/exams/${examId}/export`)">
          导出
        </RouterLink>
      </nav>

      <!-- 分享链接 -->
      <section class="block">
        <h2 class="block__title">分享链接</h2>
        <div class="share">
          <code class="share__url">{{ shareLink }}</code>
          <button class="link" type="button" @click="copyShare">
            {{ copied ? '已复制' : '复制' }}
          </button>
          <a
            v-if="exam.status === EXAM_STATUS.RUNNING"
            class="link"
            :href="shareLink"
            target="_blank"
            rel="noopener noreferrer"
          >
            打开
          </a>
          <button
            class="link link--danger"
            type="button"
            :disabled="regenerating"
            @click="regenerate"
          >
            {{ regenerating ? '生成中…' : '重新生成链接' }}
          </button>
        </div>
        <p class="hint">
          考生凭该链接访问，无需登录。未「开放」时链接不可用。
        </p>
      </section>

      <p v-if="error" class="hint hint--error">{{ error }}</p>

      <!-- 考试设置：限时 / 起止 / 及格线 -->
      <section class="block">
        <h2 class="block__title">考试设置</h2>
        <div class="settings">
          <div class="field">
            <span class="field__label">限时（分钟）</span>
            <input
              v-model="settings.durationMin"
              class="input"
              type="number"
              min="1"
              max="1440"
              placeholder="留空 = 不限时"
            />
          </div>
          <div class="field">
            <span class="field__label">开考时间</span>
            <DateTimeField v-model="settings.startLocal" placeholder="留空 = 立即可以进入" />
          </div>
          <div class="field">
            <span class="field__label">截止时间</span>
            <DateTimeField v-model="settings.endLocal" placeholder="留空 = 不自动关闭" />
          </div>
          <div class="field">
            <span class="field__label">及格线（分）</span>
            <input
              v-model="settings.passScore"
              class="input"
              type="number"
              min="0"
              step="0.5"
              placeholder="留空 = 满分 60%"
            />
          </div>
        </div>
        <div class="settings__actions">
          <button
            class="button button--primary"
            type="button"
            :disabled="savingSettings"
            @click="saveSettings"
          >
            {{ savingSettings ? '保存中…' : '保存设置' }}
          </button>
          <span class="hint hint--inline">
            限时从考生点击「开始答题」起算；起止时间按本机时区填写，保存时转成 UTC。
          </span>
        </div>
      </section>

      <!-- 导入题目 -->
      <section class="block">
        <h2 class="block__title">导入题目</h2>
        <p class="hint">
          粘贴 JSON，或上传 .json / .xlsx 文件。可下载
          <a class="link" :href="QUESTION_TEMPLATE_JSON" download>JSON 模板</a>
          与
          <a class="link" :href="QUESTION_TEMPLATE_XLSX" download>Excel 模板</a>。
        </p>

        <textarea
          v-model="jsonText"
          class="import__input"
          rows="6"
          placeholder='[{"type":1,"stem":"题干","options":[{"key":"A","text":"选项"}],"answer":"A","score":5}]'
        />

        <div class="import__actions">
          <label class="checkbox">
            <input v-model="replaceOnImport" type="checkbox" />
            <span>先清空已有题目</span>
          </label>
          <button
            class="button button--primary"
            type="button"
            :disabled="busy || !jsonText.trim()"
            @click="importFromText"
          >
            {{ busy ? '导入中…' : '导入 JSON' }}
          </button>
          <FileUploader
            class="composer__upload"
            accept=".json,.xlsx"
            :disabled="busy"
            :label="busy ? '导入中…' : '选择题目文件，或拖拽到此处'"
            hint="支持 .json / .xlsx"
            compact
            @select="importFromFile"
          />
        </div>
      </section>

      <!-- 题目列表 -->
      <section class="block">
        <div class="block__head">
          <h2 class="block__title">题目（{{ questions.length }}）</h2>
          <button
            v-if="!editorOpen"
            class="button button--sm"
            type="button"
            @click="openCreate"
          >
            新增题目
          </button>
        </div>

        <!-- 行内编辑器：新建与编辑共用 -->
        <form v-if="editorOpen" ref="editorRef" class="editor" @submit.prevent="saveQuestion">
          <div class="editor__grid">
            <div class="field">
              <span class="field__label">题型</span>
              <SelectField
                :model-value="editor.type"
                :options="QUESTION_TYPES"
                @update:model-value="onTypeSelect"
              />
            </div>
            <div class="field">
              <span class="field__label">分值</span>
              <input v-model="editor.score" class="input" type="number" min="0" step="0.5" />
            </div>
          </div>

          <div class="field">
            <span class="field__label">题干</span>
            <textarea
              ref="stemInputRef"
              v-model="editor.stem"
              class="input"
              rows="3"
              placeholder="题目内容"
            />
          </div>

          <div v-if="needsOptions" class="field">
            <span class="field__label">选项（答案用选项字母，如 A 或 A,C）</span>
            <div class="editor__options">
              <div v-for="(option, index) in editor.options" :key="option.key" class="editor__option">
                <span class="editor__key">{{ option.key }}</span>
                <input v-model="option.text" class="input" type="text" :placeholder="`选项 ${option.key}`" />
                <button
                  class="link link--danger"
                  type="button"
                  :disabled="editor.options.length <= 2"
                  @click="removeOption(index)"
                >
                  移除
                </button>
              </div>
              <button
                class="link"
                type="button"
                :disabled="editor.options.length >= 8"
                @click="addOption"
              >
                + 添加选项
              </button>
            </div>
          </div>

          <div class="field">
            <span class="field__label">
              {{ editor.type === 3 ? '答案（对 / 错）' : needsOptions ? '标准答案' : '参考答案（可选）' }}
            </span>
            <SelectField
              v-if="editor.type === 3"
              :model-value="editor.answer"
              :options="[
                { value: '对', label: '对' },
                { value: '错', label: '错' },
              ]"
              @update:model-value="(value) => (editor.answer = String(value ?? ''))"
            />
            <input
              v-else
              v-model="editor.answer"
              class="input"
              type="text"
              :placeholder="needsOptions ? '如 A 或 A,C' : '主观题可留空'"
            />
          </div>

          <div class="field">
            <span class="field__label">解析（可选）</span>
            <textarea v-model="editor.analysis" class="input" rows="3" placeholder="解题思路 / 知识点说明" />
          </div>

          <div class="field">
            <span class="field__label">知识点（可选，用逗号或空格分隔）</span>
            <input v-model="editor.tags" class="input" type="text" placeholder="如：循环、列表" />
          </div>

          <div class="editor__actions">
            <button class="button button--primary" type="submit" :disabled="savingQuestion">
              {{ savingQuestion ? '保存中…' : editingId === null ? '新增题目' : '保存修改' }}
            </button>
            <button class="button" type="button" @click="closeEditor">取消</button>
            <span v-if="editingId !== null" class="hint hint--inline">
              已有答卷时只能改题干与解析——改答案或分值会让历史成绩对不上。
            </span>
          </div>
        </form>

        <p v-if="!questions.length && !editorOpen" class="hint">还没有题目，先导入或新增一道。</p>

        <ol v-else class="questions">
          <li
            v-for="question in questions"
            :key="question.id"
            class="question"
            :class="{ 'is-open': expanded === question.id }"
          >
            <div class="question__head">
              <span class="question__no">{{ question.order_no }}</span>
              <span class="badge">{{ question.type_label }}</span>
              <span class="question__stem">{{ question.stem }}</span>
              <span class="question__score">{{ question.score }} 分</span>
              <button
                class="link"
                type="button"
                @click="expanded = expanded === question.id ? null : question.id"
              >
                {{ expanded === question.id ? '收起' : '答案' }}
              </button>
              <button class="link" type="button" @click="openEdit(question)">编辑</button>
              <button
                class="link link--danger"
                type="button"
                :disabled="busy"
                @click="removeQuestion(question)"
              >
                删除
              </button>
            </div>

            <div v-if="expanded === question.id" class="question__detail">
              <ul v-if="question.options.length" class="options">
                <li v-for="option in question.options" :key="option.key">
                  <span class="options__key">{{ option.key }}</span>
                  {{ option.text }}
                </li>
              </ul>
              <p class="answer">标准答案：{{ question.answer ?? '（无）' }}</p>
              <p v-if="question.analysis" class="analysis">解析：{{ question.analysis }}</p>
              <p v-if="question.knowledge_tags.length" class="tags">
                知识点：{{ question.knowledge_tags.join('、') }}
              </p>
            </div>
          </li>
        </ol>
      </section>
    </template>
  </ContentPage>
</template>

<style scoped>
.head {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  justify-content: space-between;
  gap: 1rem;
  margin-bottom: 1.25rem;
}

.head__main {
  min-width: 0;
}

.head .title {
  margin: 0 0 0.5rem;
}

.meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  margin: 0;
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}

.head__actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
  flex-shrink: 0;
}

/* 子页面导航：下划线标签，与博客分类同一套语言。
   五个入口是**同一对象的五个视图**，不是五个动作——用标签栏表达这个语义。 */
.subnav {
  display: flex;
  flex-wrap: wrap;
  gap: 0 1.35rem;
  margin-bottom: 1.25rem;
  border-bottom: 1px solid var(--color-border-soft);
}

.subnav__item {
  padding: 0.5rem 0;
  border-bottom: 2px solid transparent;
  font-size: var(--text-sm);
  color: var(--color-text-muted);
  transition:
    color 0.16s ease,
    border-color 0.16s ease;
}

.subnav__item:hover {
  color: var(--color-text);
}

.subnav__item.is-active {
  border-bottom-color: var(--color-accent);
  color: var(--color-text);
}

/* 每个区块是一张卡：详情页有三个独立任务（分享 / 导入 / 查看题目），
   改版前三者只有 2rem 空白分隔，长页面滚动时很难判断段落边界。 */
.block {
  margin-bottom: 1rem;
  padding: 1.15rem 1.3rem 1.25rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius);
  background: var(--color-surface);
  box-shadow: var(--shadow-card);
}

.block__title {
  margin: 0 0 0.75rem;
  font-size: var(--text-base);
  font-weight: 600;
}

/* 区块标题与右侧动作同一行（「题目（12）」+「新增题目」） */
.block__head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.6rem;
}

.block__head .block__title {
  margin-bottom: 0.75rem;
}

/* ---------- 考试设置表单 ---------- */
.settings {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(13rem, 1fr));
  gap: 0.9rem;
}

.settings__actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.75rem;
  margin-top: 0.9rem;
}

/* 与按钮同排的说明文字：不要继承 .hint 的上外边距 */
.hint--inline {
  margin: 0;
}

/* ---------- 单题编辑器 ---------- */
.editor {
  display: flex;
  flex-direction: column;
  gap: 0.85rem;
  margin-bottom: 1rem;
  padding: 1rem;
  border: 1px solid var(--color-accent-border);
  border-radius: var(--radius);
  background: var(--color-surface-soft);
}

.editor__grid {
  display: grid;
  grid-template-columns: minmax(8rem, 12rem) minmax(6rem, 9rem);
  gap: 0.9rem;
}

.editor__options {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}

.editor__option {
  display: flex;
  align-items: center;
  gap: 0.5rem;
}

.editor__key {
  flex-shrink: 0;
  width: 1.4rem;
  font-size: var(--text-sm);
  color: var(--color-text-muted);
  text-align: center;
}

.editor__actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
}

.share {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.75rem;
  margin: 0 0 0.5rem;
}

/* 链接是会被复制、会贴进聊天窗口的「机器值」，用等宽字 + 凹槽底，
   与周围中文说明区分开。 */
.share__url {
  padding: 0.4rem 0.7rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-input);
  font-family: var(--font-mono);
  font-size: var(--text-sm);
  color: var(--color-text-muted);
  word-break: break-all;
}

.import__input {
  width: 100%;
  margin-bottom: 0.75rem;
  padding: 0.75rem 0.85rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-input);
  color: var(--color-text);
  font-family: var(--font-mono);
  font-size: var(--text-sm);
  line-height: 1.7;
  resize: vertical;
}

.import__input:focus {
  outline: none;
  border-color: var(--color-accent-border);
}

.import__actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.75rem;
}

.checkbox {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  font-size: var(--text-sm);
  color: var(--color-text-muted);
  cursor: pointer;
}

/* ---------- 题目列表 ---------- */
.questions {
  margin: 0;
  padding: 0;
  list-style: none;
}

.question {
  padding: 0.7rem 0.6rem;
  border-bottom: 1px solid var(--color-border-soft);
  border-radius: var(--radius-sm);
  transition: background 0.16s ease;
}

.question:last-child {
  border-bottom: none;
}

.question:hover {
  background: rgba(255, 255, 255, 0.02);
}

/* 展开时给整行一点金底，明确「这几行属于同一题」 */
.question.is-open {
  background: rgba(211, 188, 142, 0.05);
}

.question__head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  font-size: var(--text-base);
}

/* 题号做成圆形徽标：长列表里序号是最重要的定位信息，
   纯数字缩进时很容易看串行。 */
.question__no {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 1.6rem;
  height: 1.6rem;
  flex-shrink: 0;
  border-radius: 50%;
  background: var(--color-surface-soft);
  font-size: var(--text-xs);
  color: var(--color-text-dim);
  font-variant-numeric: tabular-nums;
}

.question__stem {
  flex: 1;
  min-width: 10rem;
  line-height: 1.6;
}

.question__score {
  flex-shrink: 0;
  font-size: var(--text-xs);
  color: var(--color-text-dim);
  white-space: nowrap;
}

.question__detail {
  margin: 0.7rem 0 0.2rem 2.2rem;
  padding: 0.75rem 0.9rem;
  border-radius: var(--radius-sm);
  background: var(--color-input);
  font-size: var(--text-sm);
  line-height: 1.75;
  color: var(--color-text-muted);
}

.options {
  margin: 0 0 0.6rem;
  padding: 0;
  list-style: none;
}

.options li {
  display: flex;
  align-items: baseline;
  gap: 0.5rem;
  padding: 0.15rem 0;
}

.options__key {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 1.2rem;
  height: 1.2rem;
  flex-shrink: 0;
  border: 1px solid var(--color-border);
  border-radius: 50%;
  font-size: 0.6875rem;
  color: var(--color-text-dim);
}

.answer {
  margin: 0 0 0.35rem;
  color: var(--color-ok);
}

.analysis {
  margin: 0 0 0.35rem;
}

.tags {
  margin: 0;
}

.badge {
  padding: 0.05rem 0.45rem;
  font-size: 0.6875rem;
}

.badge--2 {
  border-color: var(--color-warn-soft);
  color: var(--color-warn);
}

@media (max-width: 48rem) {
  .head__actions {
    width: 100%;
  }

  .subnav {
    flex-wrap: nowrap;
    overflow-x: auto;
    scrollbar-width: none;
  }

  .subnav::-webkit-scrollbar {
    display: none;
  }

  .subnav__item {
    white-space: nowrap;
  }

  .block {
    padding: 1rem;
  }

  .question__detail {
    margin-left: 0;
  }
}
</style>
