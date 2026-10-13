<script setup lang="ts">
/**
 * 错题本（`/exam/wrongbook`）。
 *
 * 刷题模式**无身份**，所以错题只存在**本机浏览器**里（见 `utils/wrongbook.ts`
 * 里对取舍的说明）。这个页面就是那些快照的展示与清理入口：
 * 题目与答案都是收录时的快照，不依赖服务端是否还留着那场考试。
 */
import { onMounted, ref } from 'vue'

import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
import { formatDateTime } from '../../utils/format'
import { areaPath } from '../../utils/nav'
import {
  clearWrongQuestions,
  loadWrongQuestions,
  removeWrongQuestion,
  type WrongQuestion,
} from '../../utils/wrongbook'

const dialog = useDialog()

const items = ref<WrongQuestion[]>([])
const expanded = ref<Set<string>>(new Set())

/** 刷题首页在 exam 板块的根路径；本地是 `/exam`，生产是 `exam.域名/` */
const backPath = areaPath('exam')

function refresh(): void {
  items.value = loadWrongQuestions()
}

function toggle(key: string): void {
  const next = new Set(expanded.value)
  if (next.has(key)) next.delete(key)
  else next.add(key)
  expanded.value = next
}

function remove(key: string): void {
  items.value = removeWrongQuestion(key)
}

async function clearAll(): Promise<void> {
  const confirmed = await dialog.confirm({
    title: '清空错题本',
    message: `将删除全部 ${items.value.length} 道错题记录，且无法恢复。确定吗？`,
    confirmText: '清空',
    tone: 'danger',
  })
  if (!confirmed) return
  clearWrongQuestions()
  refresh()
}

onMounted(() => {
  setPageMeta({ title: '错题本' })
  refresh()
})
</script>

<template>
  <div class="wrongbook">
    <header class="head">
      <div>
        <h1 class="head__title">错题本</h1>
        <p class="head__meta">
          共 {{ items.length }} 道 ·
          记录保存在本机浏览器，换设备或清理浏览数据后会丢失
        </p>
      </div>
      <div class="head__actions">
        <button v-if="items.length" class="button button--danger" type="button" @click="clearAll">
          清空
        </button>
        <RouterLink class="button" :to="backPath">返回刷题</RouterLink>
      </div>
    </header>

    <p v-if="!items.length" class="state">
      还没有错题。在刷题时答错的题会自动收录到这里。
    </p>

    <ul v-else class="list">
      <li v-for="item in items" :key="item.key" class="card">
        <div class="card__head">
          <span class="badge">{{ item.typeLabel }}</span>
          <span class="card__from">{{ item.examTitle }}</span>
          <span class="card__time">{{ formatDateTime(item.wrongAt) }}</span>
        </div>

        <p class="card__stem">{{ item.stem }}</p>

        <ul v-if="item.options.length" class="options">
          <li
            v-for="option in item.options"
            :key="option.key"
            class="option"
            :class="{
              'option--correct': option.key === item.correctAnswer,
              'option--wrong':
                option.key === item.userAnswer && option.key !== item.correctAnswer,
            }"
          >
            <span class="option__key">{{ option.key }}</span>
            <span>{{ option.text }}</span>
          </li>
        </ul>

        <div class="answers">
          <p class="answer answer--wrong">
            <span class="answer__label">你的答案</span>
            <span>{{ item.userAnswer ?? '未作答' }}</span>
          </p>
          <p class="answer answer--correct">
            <span class="answer__label">正确答案</span>
            <span>{{ item.correctAnswer ?? '—' }}</span>
          </p>
        </div>

        <template v-if="item.analysis">
          <button class="link" type="button" @click="toggle(item.key)">
            {{ expanded.has(item.key) ? '收起解析' : '查看解析' }}
          </button>
          <p v-if="expanded.has(item.key)" class="analysis">{{ item.analysis }}</p>
        </template>

        <div class="card__foot">
          <button class="link link--danger" type="button" @click="remove(item.key)">
            移出错题本
          </button>
        </div>
      </li>
    </ul>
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
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}

.head__actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
}

.state {
  padding: 3rem 0;
  text-align: center;
  color: var(--color-text-muted);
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
}

.card__stem {
  margin: 0 0 0.75rem;
  line-height: 1.7;
  white-space: pre-wrap;
  word-break: break-word;
}

.options {
  margin: 0 0 0.75rem;
  padding: 0;
  list-style: none;
}

.option {
  display: flex;
  gap: 0.5rem;
  padding: 0.25rem 0.5rem;
  border-radius: var(--radius-sm);
  font-size: 0.875rem;
  line-height: 1.6;
}

.option__key {
  flex-shrink: 0;
  color: var(--color-text-muted);
}

.option--correct {
  background: rgba(143, 227, 184, 0.12);
}

.option--wrong {
  background: rgba(255, 143, 174, 0.12);
}

.answers {
  display: flex;
  flex-wrap: wrap;
  gap: 1.5rem;
  margin-bottom: 0.6rem;
  font-size: 0.875rem;
}

.answer {
  display: flex;
  gap: 0.5rem;
  margin: 0;
}

.answer__label {
  color: var(--color-text-muted);
}

.answer--wrong span:last-child {
  color: var(--color-danger);
}

.answer--correct span:last-child {
  color: var(--color-ok);
}

.analysis {
  margin: 0.5rem 0 0;
  padding: 0.6rem 0.75rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-sm);
  background: var(--color-surface-soft);
  font-size: 0.875rem;
  line-height: 1.7;
  white-space: pre-wrap;
  word-break: break-word;
  color: var(--color-text-muted);
}

.card__foot {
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
