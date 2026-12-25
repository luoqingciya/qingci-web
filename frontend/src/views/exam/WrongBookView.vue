<script setup lang="ts">
/**
 * 错题本（`/exam/wrongbook`）。
 *
 * 数据在**服务端**（按 `learner_key` 归属，见 `utils/learner.ts`）：
 * 浏览器保留匿名标识，复习由间隔（1/2/4/7/15 天）调度。
 * 刷题答错进本，复习答对推进阶段，走完 5 档判「已掌握」。
 *
 * 复习作答的判卷与刷题同一原则：客观题服务端判卷，主观题（无法自动判卷）
 * 由学习者对照解析自评。作答提交前不下发答案。
 */
import { computed, nextTick, onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'
import {
  ArrowLeft, ArrowRight, BookOpenCheck, CalendarClock, Check, CircleCheck, CircleX,
  Clock3, ListRestart, RefreshCw, Search, Trash2,
} from '@lucide/vue'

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
import QuestionOptions from './QuestionOptions.vue'
import { optionsFor } from './questionState'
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
const book = ref<HTMLElement>()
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
const pending = computed(() => refreshing.value || Boolean(
  submitting.value.size || revealing.value.size || deleting.value.size,
))

function busy(id: number): boolean {
  return refreshing.value || submitting.value.has(id) || revealing.value.has(id) || deleting.value.has(id)
}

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

const TABS = [
  { key: 'due', label: '今日待复习', icon: Clock3 },
  { key: 'upcoming', label: '稍后复习', icon: CalendarClock },
  { key: 'mastered', label: '已掌握', icon: CircleCheck },
] as const

const total = computed(() => {
  const counts = data.value?.counts
  return counts ? counts.due + counts.upcoming + counts.mastered : 0
})

const keyword = ref('')
const frequent = ref(false)
const filtered = computed(() => Boolean(keyword.value.trim()) || frequent.value)
const currentItems = computed<WrongBookItem[]>(() => {
  const term = keyword.value.trim().toLocaleLowerCase()
  return (data.value?.[activeTab.value] ?? []).filter(item =>
    (!frequent.value || item.wrong_count >= 2) &&
    (!term || [item.stem, item.exam_title].some(text => text.toLocaleLowerCase().includes(term))))
})

function clearFilter() {
  keyword.value = ''
  frequent.value = false
}

const remaining = computed(() => currentItems.value.filter(item => !results.value[item.question_id]))

function focusNext(position: number) {
  const next = currentItems.value.slice(position + 1).find(item => !results.value[item.question_id])
  const item = next ?? remaining.value[0]
  if (item) focusQuestion(item.question_id)
}

function focusQuestion(id: number) {
  const question = document.getElementById(`review-${id}`)
  question?.focus({ preventScroll: true })
  question?.scrollIntoView({ block: 'start' })
}

async function focusFeedback(id: number) {
  await nextTick()
  const feedback = document.getElementById(`feedback-${id}`)
  feedback?.focus({ preventScroll: true })
  feedback?.scrollIntoView({ block: 'nearest' })
}

/** 客观题（单选/多选/判断）：服务端判卷；其余题型需自评 */
function isObjective(item: WrongBookItem): boolean {
  return [1, 2, 3].includes(item.type)
}

async function load(): Promise<void> {
  const reqId = ++loadRequestId
  if (data.value) {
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
    // 切换分组时清理已提交的作答。未提交的草稿随题目保留，防止误切分组后丢失。
    const drafts: Record<number, string> = {}
    for (const id of Object.keys(buckets).map(Number)) {
      const draft = answers.value[id]
      if (draft && !results.value[id]) drafts[id] = draft
    }
    answers.value = drafts
    results.value = {}
    solutions.value = {}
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
  if (results.value[item.question_id] || busy(item.question_id)) return
  const current = answers.value[item.question_id] ?? ''
  const picked =
    item.type === 2
      ? current.split(',').includes(key)
        ? current.split(',').filter((k) => k !== key)
        : [...current.split(',').filter(Boolean), key]
      : [key]
  answers.value = { ...answers.value, [item.question_id]: picked.join(',') }
}

/**
 * 提交后按服务端返回的复习进度更新分组计数。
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
  if (results.value[item.question_id] || busy(item.question_id)) return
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
    await focusFeedback(item.question_id)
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
  if (busy(item.question_id)) return
  revealing.value = new Set(revealing.value).add(item.question_id)
  try {
    const solution = await fetchWrongSolution(item.question_id, learnerKey)
    solutions.value = { ...solutions.value, [item.question_id]: solution }
    await focusFeedback(item.question_id)
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '解析加载失败')
  } finally {
    const next = new Set(revealing.value)
    next.delete(item.question_id)
    revealing.value = next
  }
}

async function removeItem(item: WrongBookItem): Promise<void> {
  if (busy(item.question_id)) return
  if (
    !(await dialog.confirm({
      title: '移出错题本？',
      message: '移出后不再安排这道题的复习。',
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
  focusQuestion(item.question_id)
}

/** 切换分组时与服务端对齐（提交后本地只挪了计数，列表未刷新）。 */
function switchTab(key: Tab): void {
  if (activeTab.value === key || pending.value) return
  activeTab.value = key
  if (book.value && book.value.getBoundingClientRect().top < 0) {
    book.value.scrollIntoView({ block: 'start' })
  }
  void load()
}

function stageText(result: WrongReviewResult): string {
  if (result.mastered) return '已完成 5 轮复习，移至「已掌握」'
  return `进度 ${result.stage ?? 0} / 5 · 下次复习 ${formatDateTime(result.next_review_at)}`
}

onMounted(() => {
  setPageMeta({ title: '错题本' })
  void load()
})
</script>

<template>
  <div ref="book" class="wrongbook">
    <header class="head">
      <h1><BookOpenCheck :size="27" aria-hidden="true" />错题本</h1>
      <RouterLink v-if="backPath" class="link" :to="backPath">
        <ArrowLeft :size="16" aria-hidden="true" />返回刷题
      </RouterLink>
      <button
        class="button refresh" type="button" :disabled="loading || pending"
        aria-label="刷新列表" title="刷新列表" @click="load()"
      >
        <RefreshCw :class="{ rotating: refreshing }" :size="16" aria-hidden="true" />
        <span>{{ refreshing ? '刷新中…' : '刷新列表' }}</span>
      </button>
    </header>

    <PageState v-if="loading" kind="loading" title="正在加载错题本" />
    <PageState
      v-else-if="error"
      kind="error"
      title="错题本加载失败"
      :description="error"
      action-label="重试"
      @action="load()"
    />

    <div v-else-if="data" class="workspace">
      <aside class="tools" aria-label="错题筛选">
        <div class="tabs" :class="{ 'large-counts': total > 99 }" role="group" aria-label="错题分组">
          <button
            v-for="tab in TABS"
            :key="tab.key"
            class="tab"
            type="button"
            :disabled="pending"
            :aria-pressed="activeTab === tab.key"
            @click="switchTab(tab.key)"
          >
            <component :is="tab.icon" :size="17" aria-hidden="true" />
            <span>{{ tab.label }}</span>
            <strong>{{ data.counts[tab.key] }}</strong>
          </button>
        </div>

        <div class="filters">
          <label class="search">
            <Search :size="17" aria-hidden="true" />
            <input
              v-model="keyword" class="input" type="search" placeholder="题干或试卷"
              aria-label="搜索题干或试卷"
            />
          </label>
          <label class="frequent">
            <input v-model="frequent" type="checkbox" />
            <Check :size="14" :stroke-width="3" aria-hidden="true" />
            多次答错
          </label>
          <button v-if="filtered && currentItems.length" class="link reset" type="button" @click="clearFilter">
            清除筛选
          </button>
        </div>

        <div class="guide">
          <p v-if="total" class="guide__label">共收录 {{ total }} 题</p>
          <p>答错后按 1、2、4、7、15 天的间隔安排复习，连续答对 5 次后标为已掌握。</p>
          <p>错题记录关联当前浏览器。更换设备或清除浏览数据后将无法找回。</p>
        </div>
      </aside>

      <main class="questions" :aria-busy="refreshing" aria-label="复习题目">
        <PageState
          v-if="!currentItems.length && filtered"
          kind="empty"
          title="没有符合条件的错题"
          description="请更换关键词，或清除筛选查看本组的全部题目。"
          action-label="清除筛选"
          @action="clearFilter"
        />
        <PageState
          v-else-if="!currentItems.length"
          kind="empty"
          :icon="activeTab === 'due' ? CircleCheck : BookOpenCheck"
          :title="activeTab === 'due' ? '今天没有待复习的错题' : '这个分组还没有内容'"
          :description="activeTab === 'due' && data.upcoming.length
            ? '下次复习 ' + formatDateTime(data.upcoming[0].next_review_at)
            : '刷题答错后，题目会自动加入错题本。'"
          :action-label="activeTab === 'due' && data.upcoming.length ? '提前复习' : undefined"
          @action="switchTab('upcoming')"
        />

        <template v-else>
          <div class="round" role="status" aria-atomic="true">
            <span>{{ filtered ? '筛选结果' : '本轮复习' }} {{ currentItems.length }} 题</span>
            <span class="progress" aria-hidden="true">
              <span :style="{ transform: 'scaleX(' + (1 - remaining.length / currentItems.length) + ')' }" />
            </span>
            <span>{{ remaining.length ? '已完成 ' + (currentItems.length - remaining.length) + ' 题' : '本轮复习完成' }}</span>
          </div>

          <ol class="list">
            <li
              v-for="(item, position) in currentItems"
              :key="item.question_id"
              class="question"
            >
              <div class="question-meta">
                <span class="number">{{ String(position + 1).padStart(2, '0') }}</span>
                <span class="kind">{{ item.type_label }}</span>
                <span class="source" :title="item.exam_title">{{ item.exam_title }}</span>
                <span>答错 {{ results[item.question_id]?.wrong_count ?? item.wrong_count }} 次</span>
              </div>
              <h2 :id="'review-' + item.question_id" tabindex="-1">{{ item.stem }}</h2>

              <QuestionOptions
                v-if="isObjective(item)"
                :type="item.type"
                :options="optionsFor(item)"
                :selected="answers[item.question_id]?.split(',').filter(Boolean) ?? []"
                :solution="results[item.question_id]?.answer"
                :disabled="busy(item.question_id) || !!results[item.question_id]"
                @pick="pickOption(item, $event)"
              />
              <textarea
                v-else
                v-model="answers[item.question_id]"
                class="field__textarea"
                :class="{ 'is-code': item.type === 5 }"
                :rows="item.type === 5 ? 6 : 3"
                :aria-label="'第 ' + (position + 1) + ' 题作答'"
                :readonly="busy(item.question_id) || !!results[item.question_id]"
                placeholder="写下你的答案，再查看解析进行自评"
              />

              <div
                v-if="results[item.question_id] || solutions[item.question_id]"
                :id="'feedback-' + item.question_id"
                class="result"
                :class="!results[item.question_id] ? 'result--manual'
                  : results[item.question_id].correct ? 'result--ok' : 'result--bad'"
                tabindex="-1"
              >
                <p v-if="!results[item.question_id]" class="result__verdict">对照答案自评</p>
                <p v-else class="result__verdict">
                  <component
                    :is="results[item.question_id].correct ? CircleCheck : CircleX"
                    :size="18"
                    aria-hidden="true"
                  />
                  {{ results[item.question_id].correct ? '复习通过' : '这次没答对' }}
                </p>
                <p
                  v-if="results[item.question_id]?.answer || solutions[item.question_id]?.answer"
                  class="result__answer"
                ><strong>参考答案</strong>{{ results[item.question_id]?.answer || solutions[item.question_id]?.answer }}</p>
                <p
                  v-if="results[item.question_id]?.analysis || solutions[item.question_id]?.analysis"
                  class="result__analysis"
                ><strong>解析</strong>{{ results[item.question_id]?.analysis || solutions[item.question_id]?.analysis }}</p>
                <p
                  v-else-if="!results[item.question_id]?.answer && !solutions[item.question_id]?.answer"
                  class="result__analysis"
                >这道题未提供解析。</p>
                <p v-if="results[item.question_id]" class="result__stage">
                  {{ stageText(results[item.question_id]) }}
                </p>
              </div>

              <div class="actions">
                <template v-if="results[item.question_id]">
                  <button
                    v-if="remaining.length" type="button" class="button button--primary"
                    :disabled="busy(item.question_id)" @click="focusNext(position)"
                  >
                    继续复习<ArrowRight :size="16" aria-hidden="true" />
                  </button>
                  <button
                    v-if="activeTab !== 'mastered'" class="button" type="button"
                    :disabled="busy(item.question_id)" @click="retry(item)"
                  >
                    <ListRestart :size="16" aria-hidden="true" />再做一次
                  </button>
                </template>
                <button
                  v-else-if="isObjective(item)"
                  class="button button--primary"
                  type="button"
                  :disabled="busy(item.question_id) || !answers[item.question_id]"
                  @click="submitReview(item)"
                >
                  {{ submitting.has(item.question_id) ? '提交中…' : '提交复习' }}
                </button>
                <button
                  v-else-if="!solutions[item.question_id]"
                  class="button button--primary"
                  type="button"
                  :disabled="busy(item.question_id)"
                  @click="reveal(item)"
                >
                  {{ revealing.has(item.question_id) ? '加载中…' : '查看解析后自评' }}
                </button>
                <template v-else>
                  <button
                    class="button button--primary" type="button"
                    :disabled="busy(item.question_id)" @click="submitReview(item, true)"
                  >
                    <CircleCheck :size="17" aria-hidden="true" />答对了
                  </button>
                  <button
                    class="button" type="button"
                    :disabled="busy(item.question_id)" @click="submitReview(item, false)"
                  >
                    <CircleX :size="17" aria-hidden="true" />没答对
                  </button>
                </template>
                <span v-if="!results[item.question_id]" class="schedule">
                  <template v-if="submitting.has(item.question_id) && !isObjective(item)">提交中…</template>
                  <template v-else-if="item.next_review_at && activeTab === 'upcoming'">
                    下次复习 {{ formatDateTime(item.next_review_at) }}
                  </template>
                  <template v-else>
                    最近答错 {{ formatDateTime(item.last_wrong_at) }}
                  </template>
                </span>
                <button
                  class="link remove"
                  type="button"
                  title="移出错题本"
                  aria-label="移出错题本"
                  :disabled="busy(item.question_id)"
                  @click="removeItem(item)"
                >
                  <Trash2 :size="16" aria-hidden="true" />
                  <span>{{ deleting.has(item.question_id) ? '移出中…' : '移出错题本' }}</span>
                </button>
              </div>
            </li>
          </ol>
        </template>
      </main>

    </div>
  </div>
</template>

<style scoped>
.wrongbook {
  width: min(calc(100% - 2rem), 68rem);
  margin: clamp(.75rem, 3vw, 2.25rem) auto;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  background: var(--color-canvas);
  box-shadow: var(--shadow-card);
  --pad: clamp(1rem, 3vw, 2.25rem);
  scroll-margin-top: 1.25rem;
}

.head, h1, .tab, .frequent, .round, .question-meta, .actions, .result__verdict {
  display: flex;
  align-items: center;
  gap: .65rem;
}

.head {
  margin: 0;
  padding: 1.15rem var(--pad);
  border-bottom: 1px solid var(--color-border);
}

h1 {
  margin: 0 auto 0 0;
  font-size: clamp(1.35rem, 2.3vw, 1.75rem);
  font-weight: 600;
}

h1 svg, .kind, .number { color: var(--color-accent); }
.button, .link, .tab, .frequent, input.input { min-height: 44px; }
.refresh { min-width: 44px; }
.workspace { display: grid; grid-template-columns: 16.75rem minmax(0, 1fr); }
.tools { padding: 1.75rem 1.25rem; }
.tabs { display: grid; gap: .4rem; }

.tab {
  min-width: 0;
  padding: .6rem .8rem;
  font-size: .9375rem;
  color: var(--color-text-muted);
  background: none;
  cursor: pointer;
  border: 0;
  border-radius: var(--radius-sm);
}

.tab[aria-pressed=true] {
  color: var(--color-accent);
  background: var(--color-accent-soft);
  font-weight: 600;
}

.tab:disabled { cursor: progress; }
.tab strong { margin-left: auto; font-variant-numeric: tabular-nums; }

.filters {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: .5rem;
  margin: 1.5rem 0;
  padding: 1.5rem 0 1rem;
  border-block: 1px solid var(--color-border-soft);
}

.search { position: relative; min-width: 0; width: 100%; }
.search svg { position: absolute; left: .8rem; top: 50%; transform: translateY(-50%); color: var(--color-text-muted); }
.search input { padding-left: 2.35rem; font-size: .9rem; }
.frequent { position: relative; gap: .5rem; font-size: var(--text-sm); cursor: pointer; color: var(--color-text-secondary); }
.frequent input {
  appearance: none;
  width: 1.1rem;
  height: 1.1rem;
  margin: 0;
  border: 1px solid var(--color-border-strong);
  border-radius: .35rem;
  cursor: pointer;
}
.frequent input:checked { border-color: var(--color-accent); background: var(--color-accent); }
.frequent svg { display: none; position: absolute; left: .55rem; transform: translateX(-50%); color: var(--color-on-accent); }
.frequent input:checked + svg { display: block; }
.reset { margin-left: auto; }

.guide {
  color: var(--color-text-muted);
  font-size: .8125rem;
  line-height: 1.8;
}

.guide p { margin: 0; }
.guide p + p { margin-top: .75rem; }
.guide__label { font-weight: 600; color: var(--color-text); font-size: .9375rem; }

.questions {
  min-width: 0;
  border-left: 1px solid var(--color-border);
  padding-inline: var(--pad);
}

.round, .question-meta, .schedule {
  color: var(--color-text-muted);
  font-size: .8125rem;
  font-variant-numeric: tabular-nums;
}

.round { justify-content: space-between; margin: 1.7rem 0 .5rem; }
.progress { flex: 1; height: .25rem; border-radius: 1rem; overflow: hidden; background: var(--color-border); }
.progress > span { display: block; height: 100%; background: var(--color-accent); transform-origin: left; }
.list { margin: 0; padding: 0; list-style: none; }
.question { padding: 1rem 0 1.75rem; }
.question + .question { padding-top: 1.75rem; border-top: 1px solid var(--color-border); }
.question-meta { gap: .75rem; }
.number { font-size: 1.1rem; font-weight: 600; }
.kind { font-weight: 600; }
.source {
  flex: 1;
  min-width: 0;
  border-left: 1px solid var(--color-border-strong);
  padding-left: .75rem;
  text-overflow: ellipsis;
  overflow: hidden;
  white-space: nowrap;
}

h2 {
  margin: .75rem 0 1.25rem;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  font-size: clamp(1.0625rem, 1.75vw, 1.2rem);
  font-weight: 550;
  line-height: 1.75;
  scroll-margin-top: 4rem;
}

.is-code { font-family: var(--font-mono, monospace); tab-size: 4; }
.result { margin-top: 1rem; scroll-margin-block: 1rem 5rem; }
.result__verdict { gap: .45rem; }
.result__answer, .result__analysis { color: var(--color-text-secondary); overflow-wrap: anywhere; }
.result strong { margin-right: .65rem; color: var(--color-text); font-weight: 600; }
.result__stage { padding-top: .65rem; border-top: 1px solid var(--color-border); }

.actions { margin-top: 1.2rem; flex-wrap: wrap; gap: .5rem .8rem; }
.remove { min-width: 44px; margin-left: auto; gap: .4rem; color: var(--color-text-muted); }
.remove:hover:not(:disabled) { color: var(--color-danger); background: var(--color-danger-bg); }

@media (hover:hover) {
  .tab:hover:not(:disabled,[aria-pressed=true]) { color: var(--color-text); background: var(--color-hover); }
}

@media (prefers-reduced-motion: no-preference) {
  .tab { transition: background .18s var(--ease-out), color .18s var(--ease-out); }
  .progress > span { transition: transform .24s var(--ease-out); }
  .rotating { animation: rotate 1.3s linear infinite; }
  .result { animation: reveal .18s var(--ease-out); }
  @keyframes rotate { to { transform: rotate(360deg); } }
  @keyframes reveal { from { opacity: 0; transform: translateY(.3rem); } }
}

@media (min-width: 54rem) and (min-height: 40rem) {
  .tools { align-self: start; position: sticky; top: .5rem; }
}

@media (max-width: 54rem) {
  .workspace { display: flex; flex-direction: column; padding-inline: var(--pad); }
  .tools { display: contents; }
  .tabs { grid-template-columns: repeat(3,minmax(0,1fr)); margin-top: 1rem; }
  .tab { justify-content: center; padding-inline: .25rem; }
  .tab strong { margin: 0; }
  .filters { border: 0; padding: 0; margin: 1rem 0; gap: .85rem; }
  .search { width: auto; flex: 1; }
  .search input { font-size: 1rem; }
  .questions { padding: 0; border-left: 0; border-top: 1px solid var(--color-border-soft); }
  .round { margin-top: 1rem; }
  .guide { order: 1; border-top: 1px solid var(--color-border); padding: 1.1rem 0; }
  .guide p + p { margin-top: .25rem; }
}

@media (max-width: 36rem) {
  .wrongbook { width: 100%; margin: 0; min-height: 100dvh; border: 0; border-radius: 0; }
  .head { padding-block: .75rem; gap: .3rem; }
  .refresh { padding: 0; }
  .refresh span, .tab svg, .remove span { display: none; }
  .tabs { gap: .25rem; }
  .tab { flex-wrap: wrap; gap: .15rem .3rem; font-size: .8125rem; }
  .large-counts .tab { flex-direction: column; }
  .filters { gap: .4rem .75rem; }
  .reset { flex-basis: 100%; }
  .question-meta { gap: .55rem; }
  .source { padding-left: .55rem; }
  .schedule { order: 1; flex-basis: 100%; }
  .actions { gap: .45rem; }
  .actions .button { padding-inline: .7rem; }
}
@media (max-width: 22rem) {
  .tab { flex-direction: column; }
}
@media (forced-colors: active) {
  .frequent input { appearance: auto; }
  .frequent input:checked + svg { display: none; }
  .tab[aria-pressed=true] { outline: 2px solid Highlight; }
}
</style>
