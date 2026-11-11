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

import {
  fetchWrongBook,
  removeWrongBookEntry,
  submitWrongReview,
} from '../../api/exam'
import type { WrongBookItem, WrongBookData, WrongReviewResult } from '../../api/types'
import { useToast } from '../../composables/useToast'
import { setPageMeta } from '../../composables/usePageMeta'
import { formatDateTime } from '../../utils/format'
import { getLearnerKey } from '../../utils/learner'
import { areaPath } from '../../utils/nav'

type Tab = 'due' | 'upcoming' | 'mastered'

const toast = useToast()
/** 匿名学习者标识：本地随机 UUID（见 utils/learner.ts） */
const learnerKey = getLearnerKey()

const data = ref<WrongBookData | null>(null)
const loading = ref(true)
const error = ref<string | null>(null)
const activeTab = ref<Tab>('due')

/** 每题的作答与复习结果（question_id 为键） */
const answers = ref<Record<number, string>>({})
const results = ref<Record<number, WrongReviewResult>>({})
const submitting = ref<Set<number>>(new Set())

/** 刷题首页在 exam 板块的根路径；本地是 `/exam`，生产是 `exam.域名/` */
const backPath = areaPath('exam')

const TABS: { key: Tab; label: (data: WrongBookData) => string }[] = [
  { key: 'due', label: (d) => `今日待复习 ${d.counts.due}` },
  { key: 'upcoming', label: (d) => `稍后复习 ${d.counts.upcoming}` },
  { key: 'mastered', label: (d) => `已掌握 ${d.counts.mastered}` },
]

const currentItems = computed<WrongBookItem[]>(() => data.value?.[activeTab.value] ?? [])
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

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    data.value = await fetchWrongBook(learnerKey)
  } catch (err) {
    error.value = err instanceof Error ? err.message : '加载失败'
  } finally {
    loading.value = false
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
    // 阶段推进后分组会变（可能毕业 / 回到待复习），重新拉取保持计数准确
    void load()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '提交失败')
  } finally {
    const next = new Set(submitting.value)
    next.delete(item.question_id)
    submitting.value = next
  }
}

/** 主观题自评：先拿到答案与解析再标记是否答对。 */
async function submitSelfGrade(item: WrongBookItem, passed: boolean): Promise<void> {
  const already = results.value[item.question_id]
  if (!already) {
    toast.error('先提交一次作答（可随意填写），再对照解析自评')
    return
  }
  await submitReview(item, passed)
}

async function removeItem(item: WrongBookItem): Promise<void> {
  try {
    await removeWrongBookEntry(item.question_id, learnerKey)
    await load()
    toast.success('已移出错题本')
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '移除失败')
  }
}

function retry(item: WrongBookItem): void {
  const next = { ...results.value }
  delete next[item.question_id]
  results.value = next
  answers.value = { ...answers.value, [item.question_id]: '' }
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
      <RouterLink class="button" :to="backPath">返回刷题</RouterLink>
    </header>

    <p v-if="loading" class="state">加载中…</p>
    <p v-else-if="error" class="alert">{{ error }}</p>

    <template v-else-if="data">
      <nav class="tabs">
        <button
          v-for="tab in TABS"
          :key="tab.key"
          class="tab"
          :class="{ 'is-active': activeTab === tab.key }"
          type="button"
          @click="activeTab = tab.key"
        >
          {{ tab.label(data) }}
        </button>
      </nav>

      <p v-if="!currentItems.length" class="state">
        {{ activeTab === 'due' ? '今天没有待复习的错题，去刷题页写两道吧。' : '这个分组还没有内容。' }}
      </p>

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

          <template v-if="!results[item.question_id]">
            <div v-if="displayOptions(item).length" class="options">
              <button
                v-for="option in displayOptions(item)"
                :key="option.key"
                class="option"
                :class="{ 'is-picked': isPicked(item, option.key) }"
                type="button"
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
              placeholder="凭记忆作答，提交后对照答案与解析"
            />

            <!-- 客观题：服务端判卷；主观题：先提交任意作答拿到解析，再自评 -->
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
            <div v-else class="actions">
              <button
                class="button button--sm"
                type="button"
                :disabled="submitting.has(item.question_id)"
                @click="submitSelfGrade(item, true)"
              >
                对照解析自评：答对了
              </button>
              <button
                class="button button--sm"
                type="button"
                :disabled="submitting.has(item.question_id)"
                @click="submitSelfGrade(item, false)"
              >
                没答对
              </button>
            </div>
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
              :disabled="submitting.has(item.question_id)"
              @click="removeItem(item)"
            >
              移出错题本
            </button>
          </div>
        </li>
      </ul>
    </template>
  </div>
</template>

<style scoped>
.wrongbook {
  min-height: 100vh;
  max-width: var(--content-read);
  margin: 0 auto;
  padding: 2rem 1.25rem 3rem;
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
  margin-top: 0.9rem;
  padding: 0.75rem 0.9rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-sm);
  font-size: 0.875rem;
  line-height: 1.7;
}

.result--ok {
  border-color: var(--color-ok-soft);
}

.result--bad {
  border-color: var(--color-danger-soft);
}

.result__verdict {
  margin: 0 0 0.4rem;
  font-weight: 600;
}

.result--ok .result__verdict {
  color: var(--color-ok);
}

.result--bad .result__verdict {
  color: var(--color-danger);
}

.result__answer,
.result__analysis,
.result__stage {
  margin: 0.2rem 0 0;
  color: var(--color-text-muted);
  white-space: pre-wrap;
  word-break: break-word;
}

.result__stage {
  margin-top: 0.5rem;
  font-variant-numeric: tabular-nums;
}

.card__foot {
  display: flex;
  flex-wrap: wrap;
  gap: 1rem;
  margin-top: 0.6rem;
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
  color: var(--color-danger);
}
</style>
