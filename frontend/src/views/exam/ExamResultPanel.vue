<script setup lang="ts">
/**
 * 成绩展示面板（规划书 11.12）。
 *
 * 只展示**本人分数与评语**，不含标准答案——避免考完就把题目答案传出去。
 */
import { computed } from 'vue'

import type { ExamResult } from '../../api/types'
import { formatDateTime } from '../../utils/format'

const props = defineProps<{ result: ExamResult }>()

const percentage = computed(() => {
  const max = props.result.max_score
  return max > 0 ? Math.round((props.result.total_score / max) * 100) : 0
})

function answerState(item: ExamResult['answers'][number]): string {
  if (item.needs_manual_review) return '待评判'
  if (!item.answered) return '未作答'
  if (item.score >= item.max_question_score && item.max_question_score > 0) return '满分'
  return item.score > 0 ? '部分得分' : '未得分'
}
</script>

<template>
  <section class="result">
    <header class="result__head">
      <div>
        <h2 class="result__title">{{ result.title }}</h2>
        <p class="result__meta">
          {{ result.name }} · {{ result.student_no }} ·
          {{ result.status_label }}
        </p>
      </div>
      <p class="result__score">
        <span class="result__value">{{ result.total_score }}</span>
        <span class="result__max">/ {{ result.max_score }}</span>
        <span class="result__percent">{{ percentage }}%</span>
      </p>
    </header>

    <p class="result__time">
      提交时间：{{ formatDateTime(result.submitted_at) }}
      <template v-if="result.status_label === '待评判'">
        · 主观题待老师评判后会更新总分
      </template>
    </p>

    <ol class="list">
      <li v-for="item in result.answers" :key="item.question_id" class="item">
        <div class="item__head">
          <span class="item__no">{{ item.order_no }}</span>
          <span class="badge">{{ item.type_label }}</span>
          <span class="item__stem">{{ item.stem }}</span>
          <span class="item__score">{{ item.score }} / {{ item.max_question_score }}</span>
          <span
            class="item__state"
            :class="{
              'is-ok': item.score >= item.max_question_score && item.max_question_score > 0,
              'is-pending': item.needs_manual_review,
            }"
          >
            {{ answerState(item) }}
          </span>
        </div>
        <p v-if="item.reviewer_comment" class="item__comment">
          评语：{{ item.reviewer_comment }}
        </p>
      </li>
    </ol>
  </section>
</template>

<style scoped>
.result {
  max-width: 46rem;
  margin: 0 auto;
}

.result__head {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  justify-content: space-between;
  gap: 1rem;
  margin-bottom: 0.6rem;
}

.result__title {
  margin: 0 0 0.3rem;
  font-size: 1.25rem;
  font-weight: 600;
}

.result__meta {
  margin: 0;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}

.result__score {
  display: flex;
  align-items: baseline;
  gap: 0.35rem;
  margin: 0;
}

.result__value {
  font-size: 1.75rem;
  font-weight: 600;
  color: var(--color-accent);
  font-variant-numeric: tabular-nums;
}

.result__max,
.result__percent {
  font-size: 0.875rem;
  color: var(--color-text-muted);
}

.result__time {
  margin: 0 0 1.25rem;
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.list {
  margin: 0;
  padding: 0;
  list-style: none;
}

.item {
  padding: 0.7rem 0;
  border-bottom: 1px solid rgba(255, 255, 255, 0.06);
}

.item__head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  font-size: 0.875rem;
}

.item__no {
  width: 1.5rem;
  color: var(--color-text-muted);
  font-variant-numeric: tabular-nums;
}

.item__stem {
  flex: 1;
  min-width: 10rem;
}

.item__score {
  font-size: 0.8125rem;
  font-variant-numeric: tabular-nums;
}

.item__state {
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.item__state.is-ok {
  color: #9ece6a;
}

.item__state.is-pending {
  color: #e0af68;
}

.item__comment {
  margin: 0.4rem 0 0 2.1rem;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}

.badge {
  padding: 0.05rem 0.45rem;
  border: 1px solid var(--color-border);
  border-radius: 999px;
  font-size: 0.6875rem;
  color: var(--color-text-muted);
}
</style>
