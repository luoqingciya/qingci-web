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
  updateExam,
} from '../../api/exam'
import { EXAM_MODE, EXAM_STATUS, type Exam, type ExamQuestion } from '../../api/types'
import AdminNav from '../../components/AdminNav.vue'
import ContentPage from '../../components/ContentPage.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { areaPath, areaUrl } from '../../utils/nav'

const route = useRoute()

const examId = computed(() => Number(route.params.id))

const exam = ref<Exam | null>(null)
const questions = ref<ExamQuestion[]>([])
const loading = ref(true)
const busy = ref(false)
const error = ref<string | null>(null)
const notice = ref<string | null>(null)
const jsonText = ref('')
const replaceOnImport = ref(false)
const copied = ref(false)
const expanded = ref<number | null>(null)

const shareLink = computed(() =>
  exam.value ? areaUrl('exam', `/${exam.value.token}`) : '',
)
const isPractice = computed(() => exam.value?.mode === EXAM_MODE.PRACTICE)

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
    notice.value = next === EXAM_STATUS.RUNNING ? '已开放' : '已结束'
  } catch (err) {
    error.value = err instanceof Error ? err.message : '操作失败'
  } finally {
    busy.value = false
  }
}

async function renameExam(): Promise<void> {
  if (!exam.value) return
  const title = window.prompt('考试名称', exam.value.title)
  if (!title?.trim() || title === exam.value.title) return
  busy.value = true
  try {
    exam.value = await updateExam(exam.value.id, { title: title.trim() })
    notice.value = '已更新'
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
  notice.value = null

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
    notice.value = `已导入 ${result.imported} 题，当前共 ${result.total} 题`
    jsonText.value = ''
    await load()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '导入失败'
  } finally {
    busy.value = false
  }
}

async function importFromFile(event: Event): Promise<void> {
  const input = event.target as HTMLInputElement
  const file = input.files?.[0]
  input.value = ''
  if (!file) return

  busy.value = true
  error.value = null
  notice.value = null
  try {
    const result = await importQuestionsFile(examId.value, file, replaceOnImport.value)
    notice.value = `已导入 ${result.imported} 题，当前共 ${result.total} 题`
    await load()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '导入失败'
  } finally {
    busy.value = false
  }
}

async function removeQuestion(question: ExamQuestion): Promise<void> {
  if (!window.confirm(`删除第 ${question.order_no} 题？`)) return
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
        <div>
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
          <RouterLink
            v-if="!isPractice"
            class="button"
            :to="areaPath('admin', `/exams/${examId}/participants`)"
          >
            考生名单
          </RouterLink>
          <RouterLink
            v-if="!isPractice"
            class="button"
            :to="areaPath('admin', `/exams/${examId}/submissions`)"
          >
            成绩与评判
          </RouterLink>
          <RouterLink
            v-if="!isPractice"
            class="button"
            :to="areaPath('admin', `/exams/${examId}/monitor`)"
          >
            实时监控
          </RouterLink>
          <RouterLink
            v-if="!isPractice"
            class="button"
            :to="areaPath('admin', `/exams/${examId}/stats`)"
          >
            统计分析
          </RouterLink>
          <RouterLink
            v-if="!isPractice"
            class="button"
            :to="areaPath('admin', `/exams/${examId}/export`)"
          >
            导出
          </RouterLink>
          <button class="button" type="button" :disabled="busy" @click="renameExam">
            改名称
          </button>
          <button class="button button--primary" type="button" :disabled="busy" @click="toggleStatus">
            {{ exam.status === EXAM_STATUS.RUNNING ? '结束' : '开放' }}
          </button>
          <RouterLink class="button" :to="areaPath('admin', '/exams')">返回列表</RouterLink>
        </div>
      </div>

      <!-- 分享链接 -->
      <section class="block">
        <h2 class="block__title">分享链接</h2>
        <p class="share">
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
        </p>
        <p class="hint">
          考生凭该链接访问，无需登录。未「开放」时链接不可用。
        </p>
      </section>

      <p v-if="error" class="hint hint--error">{{ error }}</p>
      <p v-else-if="notice" class="hint hint--ok">{{ notice }}</p>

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
          <label class="button">
            <input
              class="hidden"
              type="file"
              accept=".json,.xlsx"
              :disabled="busy"
              @change="importFromFile"
            />
            上传文件
          </label>
        </div>
      </section>

      <!-- 题目列表 -->
      <section class="block">
        <h2 class="block__title">题目（{{ questions.length }}）</h2>
        <p v-if="!questions.length" class="hint">还没有题目，先导入一批。</p>

        <ol v-else class="questions">
          <li v-for="question in questions" :key="question.id" class="question">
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
                  {{ option.key }}. {{ option.text }}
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
  margin-bottom: 1.5rem;
}

.title {
  margin: 0 0 0.5rem;
  font-size: 1.5rem;
  font-weight: 600;
}

.meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  margin: 0;
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.head__actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.6rem;
}

.block {
  margin-bottom: 2rem;
}

.block__title {
  margin: 0 0 0.6rem;
  font-size: 1rem;
  font-weight: 600;
}

.hint {
  margin: 0 0 0.75rem;
  font-size: 0.8125rem;
  line-height: 1.7;
  color: var(--color-text-muted);
}

.hint--error {
  color: #f7768e;
}

.hint--ok {
  color: #9ece6a;
}

.share {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.75rem;
  margin: 0 0 0.5rem;
}

.share__url {
  padding: 0.35rem 0.6rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  font-size: 0.8125rem;
  word-break: break-all;
}

.import__input {
  width: 100%;
  margin-bottom: 0.75rem;
  padding: 0.7rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: rgba(255, 255, 255, 0.03);
  color: var(--color-text);
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-size: 0.8125rem;
  line-height: 1.7;
  resize: vertical;
}

.import__input:focus {
  outline: none;
  border-color: var(--color-accent);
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
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}

.questions {
  margin: 0;
  padding: 0;
  list-style: none;
}

.question {
  padding: 0.7rem 0;
  border-bottom: 1px solid rgba(255, 255, 255, 0.06);
}

.question__head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  font-size: 0.875rem;
}

.question__no {
  width: 1.5rem;
  color: var(--color-text-muted);
  font-variant-numeric: tabular-nums;
}

.question__stem {
  flex: 1;
  min-width: 10rem;
}

.question__score {
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.question__detail {
  margin: 0.6rem 0 0 2.1rem;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}

.options {
  margin: 0 0 0.5rem;
  padding-left: 1rem;
}

.answer {
  margin: 0 0 0.3rem;
  color: #9ece6a;
}

.analysis {
  margin: 0 0 0.3rem;
}

.tags {
  margin: 0;
}

.badge {
  padding: 0.05rem 0.45rem;
  border: 1px solid var(--color-border);
  border-radius: 999px;
  font-size: 0.6875rem;
  color: var(--color-text-muted);
}

.badge--on {
  border-color: rgba(122, 162, 247, 0.6);
  color: var(--color-accent);
}

.badge--2 {
  border-color: rgba(224, 175, 104, 0.5);
  color: #e0af68;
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

.link--danger {
  color: #f7768e;
}

.hidden {
  display: none;
}
</style>
