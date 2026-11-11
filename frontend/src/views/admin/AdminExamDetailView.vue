<script setup lang="ts">
/**
 * 考试详情（规划书 11.2 / 11.3）：题目导入与管理、token 分享。
 */
import { computed, onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'

import {
  QUESTION_TEMPLATE_JSON,
  QUESTION_TEMPLATE_XLSX,
  deleteExamQuestion,
  fetchExam,
  fetchExamQuestions,
  importQuestions,
  importQuestionsFile,
  regenerateExamToken,
  updateExam,
} from '../../api/exam'
import { EXAM_MODE, EXAM_STATUS, type Exam, type ExamQuestion } from '../../api/types'
import AdminNav from '../../components/AdminNav.vue'
import ContentPage from '../../components/ContentPage.vue'
import FileUploader from '../../components/FileUploader.vue'
import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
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

async function importFromText(): Promise<void> {
  if (!jsonText.value.trim()) return
  busy.value = true
  error.value = null

  let parsed: unknown
  try {
    parsed = JSON.parse(jsonText.value)
  } catch (err) {
    error.value = `JSON 格式错误：${err instanceof Error ? err.message : ''}`
    busy.value = false
    return
  }
  // 允许直接粘贴数组，或 {"questions": [...]}
  const list = Array.isArray(parsed)
    ? parsed
    : (parsed as { questions?: unknown[] })?.questions
  if (!Array.isArray(list)) {
    error.value = 'JSON 顶层应为数组，或含 questions 数组的对象'
    busy.value = false
    return
  }

  try {
    const result = await importQuestions(examId.value, list, replaceOnImport.value)
    toast.success(`已导入 ${result.imported} 题，当前共 ${result.total} 题`)
    jsonText.value = ''
    await load()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '导入失败'
  } finally {
    busy.value = false
  }
}

async function importFromFile(files: File[]): Promise<void> {
  const file = files[0]
  if (!file) return

  busy.value = true
  error.value = null
  try {
    const result = await importQuestionsFile(examId.value, file, replaceOnImport.value)
    toast.success(`已导入 ${result.imported} 题，当前共 ${result.total} 题`)
    await load()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '导入失败'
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
    )
      return
  busy.value = true
  try {
    await deleteExamQuestion(examId.value, question.id)
    await load()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '删除失败'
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
    error.value = '复制失败，请手动复制'
  }
}

onMounted(() => {
  setPageMeta({ title: '考试详情' })
  void load()
})
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <p v-if="loading" class="hint">加载中…</p>
    <p v-else-if="!exam" class="hint hint--error">{{ error || '考试不存在' }}</p>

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
            导入 JSON
          </button>
          <FileUploader
            class="composer__upload"
            accept=".json,.xlsx"
            :disabled="busy"
            label="选择题目文件，或拖拽到此处"
            hint="支持 .json / .xlsx"
            compact
            @select="importFromFile"
          />
        </div>
      </section>

      <!-- 题目列表 -->
      <section class="block">
        <h2 class="block__title">题目（{{ questions.length }}）</h2>
        <p v-if="!questions.length" class="hint">还没有题目，先导入一批。</p>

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
