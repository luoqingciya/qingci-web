<script setup lang="ts">
/**
 * 考试列表（规划书 11.3 / 11.9）：按分组浏览、创建、发布/结束、归档与回收站。
 *
 * 删除分两级，界面上也刻意分开：
 * - 「删除」= 移入回收站（可还原），有待评判答卷时后端要求二次确认（33007）；
 * - 「彻底删除」= 物理删除且不可逆，必须先看清将删掉多少数据、再逐字输入考试标题。
 */
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'

import { ApiError } from '../../api/client'
import {
  createExam,
  deleteExam,
  fetchExams,
  fetchPurgePreview,
  purgeExam,
  restoreExam,
  setExamArchived,
  updateExam,
} from '../../api/exam'
import { EXAM_MODE, EXAM_STATUS, type Exam, type PurgePreview } from '../../api/types'
import AdminNav from '../../components/AdminNav.vue'
import ContentPage from '../../components/ContentPage.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { formatDateTime } from '../../utils/format'
import { areaPath, areaUrl } from '../../utils/nav'

const PAGE_SIZE = 20

const GROUPS = [
  { key: 'default', label: '进行中 / 未发布' },
  { key: 'archived', label: '已归档' },
  { key: 'trash', label: '回收站' },
] as const

type GroupKey = (typeof GROUPS)[number]['key']

const route = useRoute()
const router = useRouter()

const exams = ref<Exam[]>([])
const total = ref(0)
const loading = ref(true)
const busy = ref(false)
const error = ref<string | null>(null)
const notice = ref<string | null>(null)
const copiedToken = ref<string | null>(null)

const form = reactive({ title: '', mode: EXAM_MODE.PRACTICE, token: '' })

const group = computed<GroupKey>(() => {
  const raw = route.query.group
  return raw === 'archived' || raw === 'trash' ? raw : 'default'
})
const page = computed(() => Number(route.query.page ?? 1) || 1)
const totalPages = computed(() => Math.max(1, Math.ceil(total.value / PAGE_SIZE)))

function shareLink(exam: Exam): string {
  return areaUrl('exam', `/${exam.token}`)
}

function statusLabel(exam: Exam): string {
  if (exam.status === EXAM_STATUS.RUNNING) return '进行中'
  if (exam.status === EXAM_STATUS.FINISHED) return '已结束'
  return '未发布'
}

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    const data = await fetchExams({ group: group.value, page: page.value, page_size: PAGE_SIZE })
    exams.value = data.items
    total.value = data.total
  } catch (err) {
    error.value = err instanceof Error ? err.message : '加载失败'
  } finally {
    loading.value = false
  }
}

function setGroup(next: GroupKey): void {
  void router.push({ path: areaPath('admin', '/exams'), query: { group: next } })
}

async function submit(): Promise<void> {
  if (!form.title.trim()) return
  busy.value = true
  error.value = null
  notice.value = null
  try {
    const created = await createExam({
      title: form.title.trim(),
      mode: form.mode,
      token: form.token.trim() || null,
    })
    form.title = ''
    form.token = ''
    await load()
    await router.push(areaPath('admin', `/exams/${created.id}`))
  } catch (err) {
    error.value = err instanceof Error ? err.message : '创建失败'
  } finally {
    busy.value = false
  }
}

async function toggleStatus(exam: Exam): Promise<void> {
  busy.value = true
  error.value = null
  try {
    const next =
      exam.status === EXAM_STATUS.RUNNING ? EXAM_STATUS.FINISHED : EXAM_STATUS.RUNNING
    await updateExam(exam.id, { status: next })
    notice.value = next === EXAM_STATUS.RUNNING ? '已开放' : '已结束'
    await load()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '操作失败'
  } finally {
    busy.value = false
  }
}

async function archive(exam: Exam): Promise<void> {
  busy.value = true
  error.value = null
  try {
    await setExamArchived(exam.id, !exam.archived)
    await load()
  } catch (err) {
    // 进行中的考试禁止归档，后端会给出明确提示
    error.value = err instanceof Error ? err.message : '操作失败'
  } finally {
    busy.value = false
  }
}

async function remove(exam: Exam): Promise<void> {
  if (!window.confirm(`把《${exam.title}》移入回收站？之后可在回收站还原。`)) return
  busy.value = true
  error.value = null
  notice.value = null
  try {
    await deleteExam(exam.id)
    notice.value = '已移入回收站'
    await load()
  } catch (err) {
    // 33007：还有待评判的答卷，删掉就得先还原才能继续评卷，必须显式确认
    if (err instanceof ApiError && err.code === 33007) {
      if (!window.confirm(`${err.message}。仍要移入回收站吗？`)) return
      try {
        const data = await deleteExam(exam.id, true)
        notice.value = `已移入回收站（含 ${data.pending_reviews} 份待评判答卷）`
        await load()
      } catch (retryErr) {
        error.value = retryErr instanceof Error ? retryErr.message : '删除失败'
      }
      return
    }
    error.value = err instanceof Error ? err.message : '删除失败'
  } finally {
    busy.value = false
  }
}

// ---------------- 彻底删除（规划书 11.9，不可逆） ----------------

const purgeTarget = ref<Exam | null>(null)
const purgePreview = ref<PurgePreview | null>(null)
const purgeTitle = ref('')
const purgeLoading = ref(false)

const purgeReady = computed(
  () => Boolean(purgePreview.value) && purgeTitle.value.trim() === purgePreview.value?.title,
)

async function openPurge(exam: Exam): Promise<void> {
  purgeTarget.value = exam
  purgePreview.value = null
  purgeTitle.value = ''
  purgeLoading.value = true
  error.value = null
  try {
    purgePreview.value = await fetchPurgePreview(exam.id)
  } catch (err) {
    error.value = err instanceof Error ? err.message : '无法获取删除预览'
    purgeTarget.value = null
  } finally {
    purgeLoading.value = false
  }
}

function closePurge(): void {
  purgeTarget.value = null
  purgePreview.value = null
  purgeTitle.value = ''
}

async function confirmPurge(): Promise<void> {
  const exam = purgeTarget.value
  if (!exam || !purgeReady.value) return
  busy.value = true
  error.value = null
  try {
    const data = await purgeExam(exam.id, purgeTitle.value.trim())
    notice.value = `已彻底删除《${data.title}》，同时清理 ${data.removed_files} 个抓拍文件`
    closePurge()
    await load()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '彻底删除失败'
  } finally {
    busy.value = false
  }
}

async function restore(exam: Exam): Promise<void> {
  busy.value = true
  try {
    await restoreExam(exam.id)
    await load()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '还原失败'
  } finally {
    busy.value = false
  }
}

async function copyShare(exam: Exam): Promise<void> {
  try {
    await navigator.clipboard.writeText(shareLink(exam))
    copiedToken.value = exam.token
    window.setTimeout(() => (copiedToken.value = null), 1500)
  } catch {
    error.value = '复制失败，请手动复制'
  }
}

onMounted(() => {
  setPageMeta({ title: '考试' })
  void load()
})

watch(() => route.query, load)
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <h1 class="title">考试</h1>

    <!-- 创建 -->
    <form class="composer" @submit.prevent="submit">
      <input
        v-model="form.title"
        class="composer__title"
        type="text"
        maxlength="255"
        placeholder="考试名称，如「Python 基础练习」"
      />
      <select v-model.number="form.mode" class="composer__field">
        <option :value="EXAM_MODE.PRACTICE">刷题模式</option>
        <option :value="EXAM_MODE.EXAM">考试模式</option>
      </select>
      <input
        v-model="form.token"
        class="composer__field"
        type="text"
        maxlength="32"
        placeholder="自定义 token（留空随机）"
      />
      <button class="button button--primary" type="submit" :disabled="busy || !form.title.trim()">
        创建
      </button>
    </form>

    <div class="filters">
      <button
        v-for="item in GROUPS"
        :key="item.key"
        class="chip"
        :class="{ 'is-active': group === item.key }"
        type="button"
        @click="setGroup(item.key)"
      >
        {{ item.label }}
      </button>
    </div>

    <p v-if="error" class="hint hint--error">{{ error }}</p>
    <p v-else-if="notice" class="hint hint--ok">{{ notice }}</p>
    <p v-if="loading" class="hint">加载中…</p>
    <p v-else-if="!exams.length" class="hint">这个分组下还没有内容。</p>

    <ul v-else class="list">
      <li v-for="exam in exams" :key="exam.id" class="item">
        <div class="item__main">
          <RouterLink class="item__title" :to="areaPath('admin', `/exams/${exam.id}`)">
            {{ exam.title }}
          </RouterLink>
          <p class="item__meta">
            <span class="badge" :class="`badge--${exam.mode}`">
              {{ exam.mode === EXAM_MODE.PRACTICE ? '刷题' : '考试' }}
            </span>
            <span class="badge" :class="{ 'badge--on': exam.status === EXAM_STATUS.RUNNING }">
              {{ statusLabel(exam) }}
            </span>
            <span>{{ exam.question_count ?? 0 }} 题</span>
            <span>token：{{ exam.token }}</span>
            <span>{{ formatDateTime(exam.created_at) }}</span>
          </p>
        </div>
        <div class="item__actions">
          <button class="link" type="button" :disabled="busy" @click="copyShare(exam)">
            {{ copiedToken === exam.token ? '已复制' : '复制链接' }}
          </button>
          <a
            v-if="exam.status === EXAM_STATUS.RUNNING"
            class="link"
            :href="shareLink(exam)"
            target="_blank"
            rel="noopener noreferrer"
          >
            打开
          </a>
          <button class="link" type="button" :disabled="busy" @click="toggleStatus(exam)">
            {{ exam.status === EXAM_STATUS.RUNNING ? '结束' : '开放' }}
          </button>
          <button
            v-if="group !== 'trash'"
            class="link"
            type="button"
            :disabled="busy"
            @click="archive(exam)"
          >
            {{ exam.archived ? '取消归档' : '归档' }}
          </button>
          <button v-if="group === 'trash'" class="link" type="button" :disabled="busy" @click="restore(exam)">
            还原
          </button>
          <button
            v-if="group === 'trash'"
            class="link link--danger"
            type="button"
            :disabled="busy"
            @click="openPurge(exam)"
          >
            彻底删除
          </button>
          <button
            v-else
            class="link link--danger"
            type="button"
            :disabled="busy"
            @click="remove(exam)"
          >
            删除
          </button>
        </div>
      </li>
    </ul>

    <nav v-if="totalPages > 1" class="pager">
      <button
        class="pager__button"
        type="button"
        :disabled="page <= 1"
        @click="router.push({ query: { ...route.query, page: page - 1 } })"
      >
        上一页
      </button>
      <span class="pager__info">{{ page }} / {{ totalPages }}</span>
      <button
        class="pager__button"
        type="button"
        :disabled="page >= totalPages"
        @click="router.push({ query: { ...route.query, page: page + 1 } })"
      >
        下一页
      </button>
    </nav>

    <!-- 彻底删除确认：不可逆操作，先摆出代价，再要求逐字输入标题 -->
    <div v-if="purgeTarget" class="overlay" @click.self="closePurge">
      <div class="dialog">
        <h2 class="dialog__title">彻底删除《{{ purgeTarget.title }}》</h2>

        <p class="dialog__warning">
          此操作<strong>不可逆</strong>：数据库记录与磁盘上的抓拍文件都会被物理删除，
          无法通过回收站还原。
        </p>

        <p v-if="purgeLoading" class="hint">正在统计将删除的数据…</p>
        <template v-else-if="purgePreview">
          <ul class="dialog__stats">
            <li><span>考生名单</span>{{ purgePreview.participants }} 人</li>
            <li><span>答卷</span>{{ purgePreview.submissions }} 份</li>
            <li><span>作答记录</span>{{ purgePreview.answers }} 条</li>
            <li><span>题目</span>{{ purgePreview.questions }} 道</li>
            <li><span>监考事件</span>{{ purgePreview.proctor_events }} 条</li>
            <li>
              <span>抓拍文件</span>
              {{ purgePreview.snapshot_files }} 个（记录 {{ purgePreview.proctor_snapshots }} 条）
            </li>
          </ul>

          <p class="dialog__ask">
            请输入考试标题 <code>{{ purgePreview.title }}</code> 以确认：
          </p>
          <input
            v-model="purgeTitle"
            class="dialog__input"
            type="text"
            :placeholder="purgePreview.title"
            autocomplete="off"
          />
        </template>

        <div class="dialog__actions">
          <button class="button" type="button" @click="closePurge">取消</button>
          <button
            class="button button--danger"
            type="button"
            :disabled="!purgeReady || busy"
            @click="confirmPurge"
          >
            {{ busy ? '删除中…' : '确认彻底删除' }}
          </button>
        </div>
      </div>
    </div>
  </ContentPage>
</template>

<style scoped>
.title {
  margin: 0 0 1.25rem;
  font-size: 1.5rem;
  font-weight: 600;
}

.composer {
  display: flex;
  flex-wrap: wrap;
  gap: 0.6rem;
  margin-bottom: 1.25rem;
}

.composer__title {
  flex: 1;
  min-width: 12rem;
  padding: 0.45rem 0.7rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: rgba(255, 255, 255, 0.03);
  color: var(--color-text);
  font-size: 0.875rem;
}

.composer__field {
  padding: 0.45rem 0.6rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: rgba(255, 255, 255, 0.03);
  color: var(--color-text);
  font-size: 0.8125rem;
}

.composer__title:focus,
.composer__field:focus {
  outline: none;
  border-color: var(--color-accent);
}

.filters {
  display: flex;
  flex-wrap: wrap;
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
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  justify-content: space-between;
  gap: 1rem;
  padding: 0.9rem 0;
  border-bottom: 1px solid rgba(255, 255, 255, 0.06);
}

.item__main {
  flex: 1;
  min-width: 14rem;
}

.item__title {
  font-size: 0.9375rem;
}

.item__title:hover {
  color: var(--color-accent);
}

.item__meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  margin: 0.35rem 0 0;
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.badge {
  padding: 0.05rem 0.45rem;
  border: 1px solid var(--color-border);
  border-radius: 999px;
}

.badge--on {
  border-color: rgba(122, 162, 247, 0.6);
  color: var(--color-accent);
}

.badge--2 {
  border-color: rgba(224, 175, 104, 0.5);
  color: #e0af68;
}

.item__actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.7rem;
  white-space: nowrap;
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

.link:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

.link--danger {
  color: #f7768e;
}

.pager {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 1rem;
  margin-top: 1.5rem;
}

.pager__button {
  padding: 0.3rem 0.85rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: transparent;
  font-size: 0.8125rem;
  cursor: pointer;
}

.pager__button:disabled {
  opacity: 0.4;
  cursor: not-allowed;
}

.pager__info {
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}

.overlay {
  position: fixed;
  inset: 0;
  z-index: 50;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 1.5rem;
  background: rgba(6, 8, 11, 0.72);
}

.dialog {
  width: 100%;
  max-width: 30rem;
  padding: 1.1rem 1.25rem 1.25rem;
  border: 1px solid var(--color-border);
  border-radius: 0.6rem;
  background: var(--color-surface);
}

.dialog__title {
  margin: 0 0 0.6rem;
  font-size: 1.0625rem;
  font-weight: 600;
}

.dialog__warning {
  margin: 0 0 0.9rem;
  padding: 0.5rem 0.7rem;
  border: 1px solid rgba(247, 118, 142, 0.5);
  border-radius: 0.375rem;
  font-size: 0.8125rem;
  line-height: 1.7;
  color: #f7768e;
}

.dialog__stats {
  margin: 0 0 0.9rem;
  padding: 0;
  list-style: none;
  font-size: 0.8125rem;
}

.dialog__stats li {
  display: flex;
  justify-content: space-between;
  padding: 0.28rem 0;
  border-bottom: 1px solid rgba(255, 255, 255, 0.05);
}

.dialog__stats li span {
  color: var(--color-text-muted);
}

.dialog__ask {
  margin: 0 0 0.45rem;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}

.dialog__ask code {
  color: var(--color-text);
}

.dialog__input {
  width: 100%;
  padding: 0.5rem 0.7rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: rgba(255, 255, 255, 0.03);
  color: var(--color-text);
  font-size: 0.875rem;
}

.dialog__input:focus {
  outline: none;
  border-color: #f7768e;
}

.dialog__actions {
  display: flex;
  justify-content: flex-end;
  gap: 0.6rem;
  margin-top: 1.1rem;
}

.button--danger {
  border-color: #f7768e;
  color: #f7768e;
}
</style>
