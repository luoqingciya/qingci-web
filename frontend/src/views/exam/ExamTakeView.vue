<script setup lang="ts">
/**
 * 考生入口（``/exam/:token``）。
 *
 * 拉取考试信息后按模式分流：刷题 → 刷题面板；考试 → 考试面板（名单校验 + 倒计时）。
 * 只请求一次 take info，两个面板都通过 props 接收，避免重复请求。
 */
import { computed, onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'

import { ApiError } from '../../api/client'
import { fetchTakeInfo } from '../../api/exam'
import type { TakeInfo } from '../../api/types'
import { EXAM_MODE } from '../../api/types'
import { setPageMeta } from '../../composables/usePageMeta'
import ExamPanel from './ExamPanel.vue'
import PracticePanel from './PracticePanel.vue'

const route = useRoute()
const token = computed(() => String(route.params.token ?? ''))

const info = ref<TakeInfo | null>(null)
const loading = ref(true)
const unavailable = ref<string | null>(null)
const error = ref<string | null>(null)

onMounted(async () => {
  try {
    const data = await fetchTakeInfo(token.value)
    info.value = data
    setPageMeta({ title: `${data.title} · ${data.mode_label}` })
  } catch (err) {
    // 33001 不存在/已结束、33003 尚未开放：都属于「链接不可用」，给出友好提示
    if (err instanceof ApiError && [33001, 33003].includes(err.code)) {
      unavailable.value = err.message
    } else {
      error.value = err instanceof Error ? err.message : '加载失败'
    }
  } finally {
    loading.value = false
  }
})
</script>

<template>
  <div class="take">
    <p v-if="loading" class="state">加载中…</p>

    <div v-else-if="unavailable" class="state">
      <p class="state__title">{{ unavailable }}</p>
      <p class="state__hint">请向出题人确认链接是否仍然有效。</p>
    </div>

    <div v-else-if="error || !info" class="state">
      <p class="state__title">加载失败</p>
      <p class="state__hint">{{ error }}</p>
    </div>

    <PracticePanel
      v-else-if="info.mode === EXAM_MODE.PRACTICE"
      :info="info"
      :token="token"
    />
    <ExamPanel v-else :info="info" :token="token" />
  </div>
</template>

<style scoped>
/* 考生页也是「一块画布」：与博客、关于、后台保持同一套承载语言。
   改版前标题、搜索框、题目卡片直接散落在渐变背景上，卡片边框与背景
   几乎没有分界，整页像没做完。 */
.take {
  width: calc(100% - 2rem);
  /* 44rem 而不是 60rem：题目卡片的自然宽度约 34rem，画布再宽就只剩空白。
     考试页的目标是「专注一题」，宽度本身就是干扰控制的一部分。 */
  max-width: 44rem;
  /* 下限用固定值而不是 100vh：题目少时（例如 6 题）画布若撑满整屏，
     下方会空出近半屏，看起来像加载失败。内容多时画布自然被撑高。 */
  min-height: 34rem;
  margin: 1.5rem auto;
  padding: 1.5rem 1.5rem 2.5rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  background: var(--color-canvas);
  box-shadow: var(--shadow-card);
}

.state {
  padding: 5rem 1.25rem;
  text-align: center;
  color: var(--color-text-muted);
}

.state__title {
  margin: 0 0 0.5rem;
  font-size: var(--text-lg);
  color: var(--color-text);
}

.state__hint {
  margin: 0;
  font-size: var(--text-sm);
}

@media (max-width: 48rem) {
  .take {
    width: calc(100% - 1rem);
    margin: 0.5rem auto;
    padding: 1rem 1rem 2rem;
  }
}
</style>
