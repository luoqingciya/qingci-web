<script setup lang="ts">
import { CircleCheck, Clock3, MessageSquareText } from '@lucide/vue'
import { computed, ref, watch } from 'vue'

import type { ExamResult, ExamResultAnswer } from '../../api/types'
import { formatDateTime } from '../../utils/format'

const props = defineProps<{ result: ExamResult }>()
const percentage = computed(() => {
  const { total_score, max_score } = props.result
  return max_score > 0 ? Math.round((total_score / max_score) * 100) : null
})

const pending = computed(() => props.result.answers.filter(item => item.needs_manual_review))
const awaitingReview = computed(() => props.result.status === 1 || pending.value.length > 0)

function answerState(item: ExamResultAnswer) {
  if (item.needs_manual_review) return '待评判'
  if (!item.answered) return '未作答'
  if (item.score >= item.max_question_score && item.max_question_score > 0) return '满分'
  return item.score > 0 ? '部分得分' : '未得分'
}

// 考生只能看到自己的分数与评语。待评判题目的暂记分数不能当成失分。
const groups = computed(() => {
  const answers = props.result.answers
  return [
    { label: '全部', items: answers },
    { label: '失分', items: answers.filter(a => !a.needs_manual_review && a.score < a.max_question_score) },
    { label: '待评判', items: pending.value },
    { label: '有评语', items: answers.filter(a => a.reviewer_comment) },
  ].filter(group => group.items.length > 0)
})
const filter = ref('全部')
const items = computed(() =>
  groups.value.find(group => group.label === filter.value)?.items ?? props.result.answers,
)
watch(() => props.result, () => { filter.value = '全部' })
</script>

<template>
  <section class="grade" aria-label="考试成绩">
    <header class="grade__summary">
      <div class="grade__info">
        <p class="grade__status" :class="{ 'is-pending': awaitingReview }" role="status">
          <Clock3 v-if="awaitingReview" :size="16" aria-hidden="true" />
          <CircleCheck v-else :size="16" aria-hidden="true" />
          考试成绩 · {{ result.status_label }}
        </p>
        <h1>{{ result.title }}</h1>
        <p class="grade__student">
          <span>{{ result.name }}</span>
          <span>学号 {{ result.student_no }}</span>
        </p>
        <p v-if="result.submitted_at" class="grade__time">
          提交于 <time :datetime="result.submitted_at">{{ formatDateTime(result.submitted_at) }}</time>
        </p>
      </div>
      <div class="grade__score">
        <span>{{ awaitingReview ? '当前得分' : '总得分' }}</span>
        <p><strong>{{ result.total_score }}</strong> / {{ result.max_score }}</p>
        <template v-if="percentage !== null && !awaitingReview">
          <div class="grade__meter" aria-hidden="true">
            <span :style="{ transform: `scaleX(${Math.min(1, Math.max(0, percentage / 100))})` }" />
          </div>
          <span>得分率 {{ percentage }}%</span>
        </template>
      </div>
    </header>

    <p v-if="awaitingReview" class="grade__notice">
      <template v-if="pending.length">还有 {{ pending.length }} 道题待评判。</template>
      老师评判完成后，可重新查询最终成绩。
    </p>

    <div class="grade__details">
      <div class="grade__heading">
        <h2>逐题得分</h2>
        <div v-if="groups.length > 1" class="grade__filters" role="group" aria-label="筛选题目">
          <button
            v-for="group in groups"
            :key="group.label"
            type="button"
            :aria-pressed="filter === group.label"
            @click="filter = group.label"
          >{{ group.label }} <span>{{ group.items.length }}</span></button>
        </div>
        <span v-else>共 {{ result.answers.length }} 题</span>
      </div>

      <ol v-if="items.length" class="grade__list" :aria-label="`${filter}，共 ${items.length} 题`">
        <li v-for="item in items" :key="item.question_id" :value="item.order_no">
          <div class="question__meta">
            <span class="question__no">第 {{ item.order_no }} 题</span>
            <span>{{ item.type_label }}</span>
            <span class="question__points">
              <span :class="{
                'is-full': answerState(item) === '满分',
                'is-pending': item.needs_manual_review,
              }">{{ answerState(item) }}</span>
              <span class="question__score">
                <strong>{{ item.needs_manual_review ? '—' : item.score }}</strong> / {{ item.max_question_score }}
              </span>
            </span>
          </div>
          <p class="question__stem">{{ item.stem }}</p>
          <div v-if="item.reviewer_comment" class="question__comment">
            <MessageSquareText :size="15" aria-hidden="true" />
            <div><strong>老师评语</strong><p>{{ item.reviewer_comment }}</p></div>
          </div>
        </li>
      </ol>
      <p v-else class="grade__empty">暂无逐题得分</p>
    </div>
  </section>
</template>

<style scoped>
.grade {
  --inset: clamp(1rem, 4vw, 1.75rem);
  container-type: inline-size;
  width: 100%;
  max-width: 42rem;
  margin-inline: auto;
  color: var(--color-text-muted);
  background: var(--color-canvas);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow-card);
  font-size: var(--text-sm);
  font-variant-numeric: tabular-nums;
  overflow-wrap: anywhere;
}

.grade :is(h1, h2, p) {
  margin: 0;
  overflow-wrap: anywhere;
}

.grade__student span,
.question__comment > div {
  min-width: 0;
}

.grade__summary {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: center;
  gap: 1.5rem;
  padding: var(--inset);
  background: linear-gradient(115deg, var(--color-accent-soft), transparent 72%);
  border-radius: var(--radius-lg) var(--radius-lg) 0 0;
  border-bottom: 1px solid var(--color-border-soft);
}

.grade__status,
.grade__student,
.grade__heading,
.grade__filters,
.question__meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.2rem 0.65rem;
}

.grade__status {
  gap: 0.4rem;
  color: var(--color-ok);
}

.grade h1 {
  margin-block: 0.5rem 0.75rem;
  font-size: clamp(1.25rem, 4vw, 1.55rem);
  line-height: 1.4;
  color: var(--color-text);
}

.grade__student span:first-child,
.grade h2,
.question__score strong,
.question__stem {
  color: var(--color-text);
}

.grade__score {
  min-width: 7.5rem;
  text-align: end;
}

.grade__score strong {
  color: var(--color-accent);
  font-size: 2.35rem;
  line-height: 1.25;
  font-weight: 600;
}

.grade__meter {
  margin-block: 0.5rem 0.3rem;
  height: 0.32rem;
  background: var(--color-border);
  border-radius: var(--radius-pill);
  overflow: hidden;
}

.grade__meter span {
  display: block;
  height: 100%;
  background: var(--gradient-accent);
  transform-origin: left;
  border-radius: inherit;
}

@media (prefers-reduced-motion: no-preference) {
  .grade__meter span {
    animation: reveal-score 440ms var(--ease-out) backwards;
  }

  @keyframes reveal-score {
    from { transform: scaleX(0); }
  }
}

.grade__notice {
  padding: 0.7rem var(--inset);
  background: var(--color-warn-bg);
}

.grade__notice,
.is-pending {
  color: var(--color-warn);
}

.grade__details {
  padding: 0.5rem var(--inset);
}

.grade__heading {
  min-height: 3rem;
  justify-content: space-between;
  padding-block: 0.25rem;
}

.grade h2 {
  font-size: 1rem;
}

.grade__filters {
  gap: 0.25rem;
}

.grade__filters button {
  min-height: 44px;
  padding: 0.25rem 0.55rem;
  border: none;
  border-radius: var(--radius-sm);
  background: transparent;
  cursor: pointer;
  transition: background-color 160ms ease, color 160ms ease;
}

.grade__filters button:hover {
  color: var(--color-text);
  background: var(--color-surface-strong);
}

.grade__filters button[aria-pressed="true"] {
  color: var(--color-accent);
  background: var(--color-accent-soft);
}

.grade__list {
  list-style: none;
  margin: 0;
  padding: 0;
}

.grade__list li,
.grade__empty {
  border-top: 1px solid var(--color-border-soft);
  padding-block: 1rem;
}

.question__no,
.question__comment strong {
  color: var(--color-accent);
  font-weight: 500;
}

.question__points {
  display: flex;
  gap: 0.65rem;
  margin-inline-start: auto;
}

.is-full {
  color: var(--color-ok);
}

.question__score {
  min-width: 3.75rem;
  text-align: end;
}

.question__stem,
.question__comment p {
  white-space: pre-wrap;
}

.grade .question__stem {
  margin-top: 0.4rem;
  font-size: var(--text-base);
}

.question__comment {
  display: flex;
  gap: 0.45rem;
  margin-top: 0.7rem;
  padding-inline-start: 0.8rem;
  border-left: 2px solid var(--color-accent-border);
}

.question__comment svg {
  flex: none;
  margin-top: 0.25rem;
  color: var(--color-accent);
}

@container (max-width: 30rem) {
  .grade__summary {
    grid-template-columns: minmax(0, 1fr);
    gap: 0.9rem;
  }

  .grade__score {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0.2rem 0.5rem;
    text-align: start;
  }

  .grade__score strong {
    font-size: 1.85rem;
  }

  .grade__meter {
    order: 1;
    flex-basis: 100%;
    margin-block: 0.25rem 0;
  }

  .grade__filters {
    width: 100%;
  }

  .grade__filters button {
    flex: 1 0 auto;
    padding-inline: 0.32rem;
  }

  .question__meta,
  .question__points {
    gap: 0.2rem 0.4rem;
  }

  .question__score {
    min-width: 0;
  }
}

@container (max-width: 18rem) {
  .grade__filters:has(button:nth-child(4)) {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .question__meta {
    font-size: 0.765rem;
  }
}
</style>
