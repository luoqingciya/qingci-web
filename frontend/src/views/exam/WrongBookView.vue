<script setup lang="ts">
/**
 * 错题本（`/exam/wrongbook`）。
 *
 * 数据在**服务端**（按 `learner_key` 归属，见 `utils/learner.ts`）：
 * 清缓存 / 换设备不再丢错题，且复习由艾宾浩斯间隔（1/2/4/7/15 天）调度——
 * 刷题答错进本，复习答对推进阶段，走完 5 档判「已掌握」。
 *
 * 复习作答的判卷与刷题同一原则：客观题服务端判卷，主观题（无法自动判卷）
 * 由学习者对照解析自评。作答提交前不下发答案。
 */
import { computed, onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'

import {
  fetchWrongBook,
  fetchWrongSolution,
  removeWrongBookEntry,
  submitWrongReview,
} from '../../api/exam'
import type {
  WrongBookCounts,
  WrongBookItem,
  WrongBookData,
  WrongReviewResult,
  WrongSolution,
} from '../../api/types'
import { useDialog } from '../../composables/useDialog'
import { useToast } from '../../composables/useToast'
import { setPageMeta } from '../../composables/usePageMeta'
import PageState from '../../components/PageState.vue'
import { formatDateTime } from '../../utils/format'
import { getLearnerKey } from '../../utils/learner'
import { areaPath } from '../../utils/nav'

type Tab = 'due' | 'upcoming' | 'mastered'

const dialog = useDialog()
const toast = useToast()
const route = useRoute()
/** 匿名学习者标识：本地随机 UUID（见 utils/learner.ts） */
const learnerKey = getLearnerKey()

const data = ref<WrongBookData | null>(null)
const loading = ref(true)
const refreshing = ref(false)
const error = ref<string | null>(null)
const activeTab = ref<Tab>('due')
let loadRequestId = 0

/** 每题的作答与复习结果（question_id 为键） */
const answers = ref<Record<number, string>>({})
const results = ref<Record<number, WrongReviewResult>>({})
/** 已「查看解析」的题目（自评前先看答案，不推进复习阶段） */
const solutions = ref<Record<number, WrongSolution>>({})
/** 每道题当前计入的分组，防止「再做一次」重复扣减或已掌握页签错乱计数 */
const itemBucket = ref<Record<number, Tab>>({})
const submitting = ref<Set<number>>(new Set())
const revealing = ref<Set<number>>(new Set())
const deleting = ref<Set<number>>(new Set())

/**
 * 返回刷题页的地址。
 *
 * 早期实现固定跳 `areaPath('exam')`（即 `exam.域名/`），而 exam 根路径本身
 * 是一条 404 路由——「返回刷题」直接把人送进 404，404 页的「返回首页」又指回
 * 同域根路径，形成死循环。现在用刷题页带过来的 `?from=<token>` 精确回到那一场；
 * 直接打开错题本（没有来源信息）时不显示该按钮，避免把人送进 404。
 */
const backPath = computed(() => {
  const from = route.query.from
  const token = Array.isArray(from) ? from[0] : from
  return typeof token === 'string' && token
    ? areaPath('exam', `/${encodeURIComponent(token)}`)
    : ''
})

const TABS: { key: Tab; label: (data: WrongBookData) => string }[] = [
  { key: 'due', label: (d) => `今日待复习 ${d.counts.due}` },
  { key: 'upcoming', label: (d) => `稍后复习 ${d.counts.upcoming}` },
  { key: 'mastered', label: (d) => `已掌握 ${d.counts.mastered}` },
]

const keyword = ref('')
const frequent = ref(false)
const currentItems = computed<WrongBookItem[]>(() => {
  const term = keyword.value.trim().toLocaleLowerCase()
  return (data.value?.[activeTab.value] ?? []).filter(item =>
    (!frequent.value || item.wrong_count >= 2) &&
    [item.stem, item.exam_title].some(text => text.toLocaleLowerCase().includes(term)))
})
/** 客观题（单选/多选/判断）：服务端判卷；其余题型需自评 */
function isObjective(item: WrongBookItem): boolean {
  return [1, 2, 3].includes(item.type)
}

/** 判断题没有选项时提供「对 / 错」。 */
function displayOptions(item: WrongBookItem): { key: string; text: string }[] {
  if (item.type === 3 && !item.options.length) {
    return [
      { key: '对', text: '正确' },
      { key: '错', text: '错误' },
    ]
  }
  return item.options
}

function correctKeysFor(item: WrongBookItem): string[] {
  const answer = results.value[item.question_id]?.answer
  if (!answer) return []
  return answer
    .split(/[,，\s]+/)
    .map((key) => key.trim())
    .filter(Boolean)
}

async function load(options: { silent?: boolean } = {}): Promise<void> {
  const reqId = ++loadRequestId
  const silent = options.silent ?? data.value !== null
  if (silent) {
    refreshing.value = true
  } else {
    loading.value = true
  }
  error.value = null
  try {
    const loaded = await fetchWrongBook(learnerKey)
    if (reqId !== loadRequestId) return
    data.value = loaded
    const buckets: Record<number, Tab> = {}
    for (const item of loaded.due) buckets[item.question_id] = 'due'
    for (const item of loaded.upcoming) buckets[item.question_id] = 'upcoming'
    for (const item of loaded.mastered) buckets[item.question_id] = 'mastered'
    itemBucket.value = buckets
    // 对齐最新服务端列表后清理旧的本地作答/判题缓存，防止在已掌握等标签展示过期结果
    results.value = {}
    solutions.value = {}
    answers.value = {}
  } catch (err) {
    if (reqId !== loadRequestId) return
    const msg = err instanceof Error ? err.message : '加载失败'
    if (data.value === null) {
      error.value = msg
    } else {
      toast.error(msg)
    }
  } finally {
    if (reqId === loadRequestId) {
      loading.value = false
      refreshing.value = false
    }
  }
}

function pickOption(item: WrongBookItem, key: string): void {
  if (results.value[item.question_id]) return
  const current = answers.value[item.question_id] ?? ''
  const picked =
    item.type === 2
      ? current.split(',').includes(key)
        ? current.split(',').filter((k) => k !== key)
        : [...current.split(',').filter(Boolean), key]
      : [key]
  answers.value = { ...answers.value, [item.question_id]: picked.join(',') }
}

function isPicked(item: WrongBookItem, key: string): boolean {
  return (answers.value[item.question_id] ?? '').split(',').includes(key)
}

/**
 * 目测更新分组计数。
 *
 * 提交后**不再整页重新拉取**：那会让页面闪回加载态，刚拿到的答案与解析
 * 在几十毫秒内被冲掉（原始反馈就是「解析闪一下就不见了」）。
 * 这里只把计数按本地结果挪一格，用户切换分组或点「刷新」时再与服务端对齐。
 */
function adjustCountsAfterReview(questionId: number, result: WrongReviewResult): void {
  const current = data.value
  if (!current) return
  const prevBucket = itemBucket.value[questionId]
  const nextBucket: Tab = result.mastered ? 'mastered' : 'upcoming'
  if (!prevBucket || prevBucket === nextBucket) return
  const counts: WrongBookCounts = { ...current.counts }
  counts[prevBucket] = Math.max(0, counts[prevBucket] - 1)
  counts[nextBucket] += 1
  itemBucket.value = { ...itemBucket.value, [questionId]: nextBucket }
  data.value = { ...current, counts }
}

async function submitReview(item: WrongBookItem, passed?: boolean): Promise<void> {
  const userAnswer = answers.value[item.question_id] ?? null
  if (!userAnswer && passed === undefined) return
  submitting.value = new Set(submitting.value).add(item.question_id)
  try {
    const result = await submitWrongReview({
      learnerKey,
      questionId: item.question_id,
      userAnswer: userAnswer ?? undefined,
      passed,
    })
    results.value = { ...results.value, [item.question_id]: result }
    adjustCountsAfterReview(item.question_id, result)
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '提交失败')
  } finally {
    const next = new Set(submitting.value)
    next.delete(item.question_id)
    submitting.value = next
  }
}

/**
 * 查看解析：只读，不推进复习阶段。
 *
 * 主观题（填空 / 简答 / 代码）无法自动判卷，必须「先看解析再自评」。
 * 早期实现要求先提交一次作答才能自评，而主观题又没有「提交作答」按钮，
 * 于是自评永远点不动——整类题型在错题本里是完全死锁的。
 */
async function reveal(item: WrongBookItem): Promise<void> {
  revealing.value = new Set(revealing.value).add(item.question_id)
  try {
    const solution = await fetchWrongSolution(item.question_id, learnerKey)
    solutions.value = { ...solutions.value, [item.question_id]: solution }
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '解析加载失败')
  } finally {
    const next = new Set(revealing.value)
    next.delete(item.question_id)
    revealing.value = next
  }
}

async function removeItem(item: WrongBookItem): Promise<void> {
  if (deleting.value.has(item.question_id)) return
  if (
    !(await dialog.confirm({
      title: '移出错题本？',
      message: '移出后将不再安排艾宾浩斯复习提醒。',
      tone: 'danger',
      confirmText: '移出',
    }))
  ) {
    return
  }

  deleting.value = new Set(deleting.value).add(item.question_id)
  try {
    await removeWrongBookEntry(item.question_id, learnerKey)
    if (data.value) {
      const bucket = itemBucket.value[item.question_id] ?? activeTab.value
      const nextData: WrongBookData = {
        ...data.value,
        due: data.value.due.filter((x) => x.question_id !== item.question_id),
        upcoming: data.value.upcoming.filter((x) => x.question_id !== item.question_id),
        mastered: data.value.mastered.filter((x) => x.question_id !== item.question_id),
        counts: { ...data.value.counts },
      }
      if (bucket in nextData.counts) {
        nextData.counts[bucket] = Math.max(0, nextData.counts[bucket] - 1)
      }
      data.value = nextData
    }
    toast.success('已移出错题本')
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '移除失败')
  } finally {
    const next = new Set(deleting.value)
    next.delete(item.question_id)
    deleting.value = next
  }
}

function retry(item: WrongBookItem): void {
  const next = { ...results.value }
  delete next[item.question_id]
  results.value = next
  const nextSolutions = { ...solutions.value }
  delete nextSolutions[item.question_id]
  solutions.value = nextSolutions
  answers.value = { ...answers.value, [item.question_id]: '' }
}

/** 切换分组时与服务端对齐（提交后本地只挪了计数，列表未刷新）。 */
function switchTab(key: Tab): void {
  if (activeTab.value === key) return
  activeTab.value = key
  void load({ silent: true })
}

function stageText(result: WrongReviewResult): string {
  if (result.mastered) return '已掌握——这个知识点毕业了'
  return `复习阶段 ${result.stage} / 5 · 下次复习：${result.next_review_at ? formatDateTime(result.next_review_at) : '—'}`
}

onMounted(() => {
  setPageMeta({ title: '错题本' })
  void load()
})
</script>

<template>
  <div class="wrongbook">
    <header class="head">
      <div>
        <h1 class="head__title">错题本</h1>
        <p class="head__meta">
          刷题答错的题自动收录，按 1 / 2 / 4 / 7 / 15 天的间隔安排复习。
          数据按本机随机标识归属服务端存储——换设备或清理浏览数据后无法找回。
        </p>
      </div>
      <div class="head__actions">
        <RouterLink v-if="backPath" class="button" :to="backPath">返回刷题</RouterLink>
        <button class="button" type="button" :disabled="loading || refreshing" @click="load({ silent: true })">
          {{ refreshing ? '刷新中…' : '刷新列表' }}
        </button>
      </div>
    </header>

    <PageState v-if="loading" kind="loading" title="正在加载错题本" />
    <PageState
      v-else-if="error"
      kind="error"
      title="错题本加载失败"
      :description="error"
      action-label="重试"
      @action="load({ silent: false })"
    />

    <template v-else-if="data">
      <nav class="tabs" role="tablist" aria-label="错题分组">
        <button
          v-for="tab in TABS"
          :key="tab.key"
          class="tab"
          :class="{ 'is-active': activeTab === tab.key }"
          role="tab"
          :aria-selected="activeTab === tab.key"
          type="button"
          @click="switchTab(tab.key)"
        >
          {{ tab.label(data) }}
        </button>
      </nav>

      <div class="review-filter">
        <input v-model="keyword" class="input" type="search" placeholder="搜索题干或试卷" aria-label="搜索题干或试卷" />
        <label><input type="checkbox" v-model="frequent" /> 多次答错</label>
        <span aria-live="polite">{{ currentItems.length }} 题</span>
        <button v-if="keyword || frequent" type="button" class="link" @click="keyword = ''; frequent = false">清除筛选</button>
      </div>
      <PageState v-if="!currentItems.length && (keyword || frequent)" kind="empty" title="没有符合条件的错题" />
      <PageState
        v-else-if="!currentItems.length"
        kind="empty"
        :title="activeTab === 'due' ? '今天没有待复习的错题' : '这个分组还没有内容'"
        :description="activeTab === 'due' ? '去刷题页写两道题吧。' : undefined"
      />

      <ul v-else class="list">
        <li v-for="item in currentItems" :key="item.question_id" class="card">
          <div class="card__head">
            <span class="badge">{{ item.type_label }}</span>
            <span class="card__from">{{ item.exam_title }}</span>
            <span class="card__time">
              答错 {{ item.wrong_count }} 次 · 最近 {{ formatDateTime(item.last_wrong_at) }}
            </span>
          </div>

          <p class="card__stem">{{ item.stem }}</p>

          <div v-if="displayOptions(item).length" class="options">
            <button
              v-for="option in displayOptions(item)"
              :key="option.key"
              class="option"
              :class="{
                'is-picked': !results[item.question_id] && isPicked(item, option.key),
                'is-correct': Boolean(results[item.question_id]) && correctKeysFor(item).includes(option.key),
                'is-wrong':
                  results[item.question_id]?.correct === false &&
                  isPicked(item, option.key) &&
                  !correctKeysFor(item).includes(option.key),
              }"
              type="button"
              :disabled="Boolean(results[item.question_id])"
              @click="pickOption(item, option.key)"
            >
              <span class="option__key">{{ option.key }}</span>
              <span>{{ option.text }}</span>
            </button>
          </div>
          <textarea
            v-else
            v-model.trim="answers[item.question_id]"
            class="input"
            rows="3"
            :disabled="Boolean(results[item.question_id])"
            placeholder="凭记忆作答，提交后对照答案与解析"
          />

          <template v-if="!results[item.question_id]">
            <!-- 客观题：服务端判卷；主观题：先看解析，再自评 -->
            <div v-if="isObjective(item)" class="actions">
              <button
                class="button button--sm button--primary"
                type="button"
                :disabled="submitting.has(item.question_id) || !answers[item.question_id]"
                @click="submitReview(item)"
              >
                {{ submitting.has(item.question_id) ? '提交中…' : '提交复习' }}
              </button>
            </div>
            <template v-else>
              <!-- 解析块（只读，不推进阶段） -->
              <div v-if="solutions[item.question_id]" class="result result--manual">
                <p class="result__verdict">参考答案</p>
                <p v-if="solutions[item.question_id].answer" class="result__answer">
                  标准答案：{{ solutions[item.question_id].answer }}
                </p>
                <p v-if="solutions[item.question_id].analysis" class="result__analysis">
                  解析：{{ solutions[item.question_id].analysis }}
                </p>
              </div>
              <div class="actions">
                <button
                  v-if="!solutions[item.question_id]"
                  class="button button--sm button--primary"
                  type="button"
                  :disabled="revealing.has(item.question_id)"
                  @click="reveal(item)"
                >
                  {{ revealing.has(item.question_id) ? '加载中…' : '查看解析后自评' }}
                </button>
                <template v-else>
                  <button
                    class="button button--sm button--primary"
                    type="button"
                    :disabled="submitting.has(item.question_id)"
                    @click="submitReview(item, true)"
                  >
                    对照解析：答对了
                  </button>
                  <button
                    class="button button--sm"
                    type="button"
                    :disabled="submitting.has(item.question_id)"
                    @click="submitReview(item, false)"
                  >
                    没答对
                  </button>
                </template>
              </div>
            </template>
          </template>

          <!-- 复习结果 -->
          <div
            v-else
            class="result"
            :class="results[item.question_id].correct ? 'result--ok' : 'result--bad'"
          >
            <p class="result__verdict">
              {{ results[item.question_id].correct ? '复习通过' : '这次没答对' }}
            </p>
            <p v-if="results[item.question_id].answer" class="result__answer">
              标准答案：{{ results[item.question_id].answer }}
            </p>
            <p v-if="results[item.question_id].analysis" class="result__analysis">
              解析：{{ results[item.question_id].analysis }}
            </p>
            <p class="result__stage">{{ stageText(results[item.question_id]) }}</p>
          </div>

          <div class="card__foot">
            <button
              v-if="results[item.question_id] && activeTab !== 'mastered'"
              class="link"
              type="button"
              @click="retry(item)"
            >
              再做一次
            </button>
            <button
              class="link link--danger"
              type="button"
              :disabled="submitting.has(item.question_id) || deleting.has(item.question_id)"
              @click="removeItem(item)"
            >
              {{ deleting.has(item.question_id) ? '移出中…' : '移出错题本' }}
            </button>
          </div>
        </li>
      </ul>
    </template>
  </div>
</template>

<style scoped>
.review-filter { display: flex; flex-wrap: wrap; align-items: center; gap: .8rem; margin-block: 1rem; font-size: .875rem; }
.review-filter input[type=search] { width: min(100%, 18rem); padding: .45rem; }

.wrongbook {
  min-height: 100vh;
  max-width: var(--content-read);
  margin: 0 auto;
  padding: 2rem 1.25rem 3rem;
  /* 错题本原本直接浮在背景图上，卡片边界与文字对比度都随背景图亮度漂移。
     与其它内容页一致，坐到画布上。 */
  background: var(--color-canvas);
}

.head__actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.6rem;
}

.head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 1rem;
  margin-bottom: 1.25rem;
}

.head__title {
  margin: 0 0 0.3rem;
  font-size: 1.5rem;
  font-weight: 600;
}

.head__meta {
  margin: 0;
  max-width: 34rem;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}

.state {
  padding: 3rem 0;
  text-align: center;
  color: var(--color-text-muted);
}

.tabs {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
  margin-bottom: 1.1rem;
}

.tab {
  padding: 0.35rem 0.85rem;
  border: 1px solid var(--color-border);
  border-radius: 999px;
  background: transparent;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
  cursor: pointer;
}

.tab.is-active {
  border-color: var(--color-accent);
  color: var(--color-accent);
}

.list {
  display: flex;
  flex-direction: column;
  gap: 1rem;
  margin: 0;
  padding: 0;
  list-style: none;
}

.card {
  padding: 1rem 1.1rem 1.1rem;
}

.card__head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.5rem;
  margin-bottom: 0.6rem;
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.card__from {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 16rem;
}

.card__time {
  margin-left: auto;
  font-variant-numeric: tabular-nums;
}

.card__stem {
  margin: 0 0 0.75rem;
  line-height: 1.7;
  white-space: pre-wrap;
  word-break: break-word;
}

.options {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
  margin-bottom: 0.75rem;
}

.option {
  display: flex;
  align-items: flex-start;
  gap: 0.6rem;
  padding: 0.55rem 0.8rem;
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

.option.is-picked {
  border-color: var(--color-accent);
  background: var(--color-accent-soft);
}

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
  margin-top: 0.9rem;
}

.result {
  /* 判题结果的配色与排版统一在 global.css（与刷题页共用），
     这里只保留与本题卡片相关的一点内边距微调。 */
  margin-top: 0.9rem;
}

.card__foot {
  display: flex;
  flex-wrap: wrap;
  gap: 1rem;
  margin-top: 0.6rem;
}
</style>
