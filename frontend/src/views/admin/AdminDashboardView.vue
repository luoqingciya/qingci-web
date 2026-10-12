<script setup lang="ts">
/**
 * 后台仪表盘（规划书 10.4）：登录后的落地页。
 *
 * 聚合最近文章（含草稿）、最近动态、待办统计与快捷入口。
 * 「待评判考试」在 P6 考试模块落地前显示占位说明。
 */
import { computed, onMounted, ref } from 'vue'

import { fetchDashboard } from '../../api/workspace'
import type { Dashboard } from '../../api/types'
import AdminNav from '../../components/AdminNav.vue'
import ContentPage from '../../components/ContentPage.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { formatDate, formatDateTime } from '../../utils/format'
import { areaPath } from '../../utils/nav'

const data = ref<Dashboard | null>(null)
const loading = ref(true)
const error = ref<string | null>(null)

const todoStats = computed(() => data.value?.todos ?? { pending: 0, due_today: 0, overdue: 0 })

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    data.value = await fetchDashboard()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '加载失败'
  } finally {
    loading.value = false
  }
}

onMounted(() => {
  setPageMeta({ title: '仪表盘' })
  void load()
})
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <h1 class="title">仪表盘</h1>

    <p v-if="loading" class="hint">加载中…</p>
    <p v-else-if="error" class="hint hint--error">{{ error }}</p>

    <template v-else-if="data">
      <!-- 统计 -->
      <section class="stats">
        <RouterLink class="stat" :to="areaPath('admin', '/todos')">
          <span class="stat__value">{{ todoStats.pending }}</span>
          <span class="stat__label">待办中</span>
        </RouterLink>
        <RouterLink
          class="stat"
          :class="{ 'stat--warn': todoStats.due_today > 0 }"
          :to="areaPath('admin', '/todos')"
        >
          <span class="stat__value">{{ todoStats.due_today }}</span>
          <span class="stat__label">今日到期</span>
        </RouterLink>
        <RouterLink
          class="stat"
          :class="{ 'stat--danger': todoStats.overdue > 0 }"
          :to="areaPath('admin', '/todos')"
        >
          <span class="stat__value">{{ todoStats.overdue }}</span>
          <span class="stat__label">已逾期</span>
        </RouterLink>
        <RouterLink class="stat" :to="areaPath('admin', '/notes')">
          <span class="stat__value">{{ data.notes_count }}</span>
          <span class="stat__label">笔记</span>
        </RouterLink>
      </section>

      <!-- 快捷入口 -->
      <section class="block">
        <h2 class="block__title">快捷入口</h2>
        <div class="actions">
          <RouterLink class="action" :to="areaPath('admin', '/posts/new')">写文章</RouterLink>
          <RouterLink class="action" :to="areaPath('admin', '/shares/new')">发动态</RouterLink>
          <RouterLink class="action" :to="areaPath('admin', '/todos')">新建待办</RouterLink>
          <RouterLink class="action" :to="areaPath('admin', '/notes')">记笔记</RouterLink>
        </div>
      </section>

      <!-- 最近文章 -->
      <section class="block">
        <h2 class="block__title">
          最近文章
          <RouterLink class="block__more" :to="areaPath('admin', '/posts')">全部</RouterLink>
        </h2>
        <p v-if="!data.recent_posts.length" class="muted">还没有文章。</p>
        <ul v-else class="list">
          <li v-for="post in data.recent_posts" :key="post.id" class="row">
            <RouterLink class="row__title" :to="areaPath('admin', `/posts/${post.id}`)">
              {{ post.title }}
            </RouterLink>
            <span class="badge" :class="{ 'badge--on': post.status === 1 }">
              {{ post.status === 1 ? '已发布' : '草稿' }}
            </span>
            <span class="row__meta">{{ formatDateTime(post.updated_at) }}</span>
          </li>
        </ul>
      </section>

      <!-- 最近动态 -->
      <section class="block">
        <h2 class="block__title">
          最近动态
          <RouterLink class="block__more" :to="areaPath('admin', '/shares')">全部</RouterLink>
        </h2>
        <p v-if="!data.recent_shares.length" class="muted">还没有动态。</p>
        <ul v-else class="list">
          <li v-for="share in data.recent_shares" :key="share.id" class="row">
            <RouterLink class="row__title" :to="areaPath('admin', `/shares/${share.id}`)">
              {{ share.content.split('\n')[0] || '（仅图片）' }}
            </RouterLink>
            <span class="row__meta">{{ formatDate(share.created_at) }}</span>
          </li>
        </ul>
      </section>

      <!-- 待评判考试（P6） -->
      <section class="block">
        <h2 class="block__title">待评判考试</h2>
        <p class="muted">
          待评判提交数：{{ data.pending_reviews }}。
          考试模块将在 P6 阶段交付，届时此处会接入红点提示。
        </p>
      </section>

      <p class="generated">数据生成于 {{ formatDateTime(data.generated_at) }}</p>
    </template>
  </ContentPage>
</template>

<style scoped>
.title {
  margin: 0 0 1.25rem;
  font-size: 1.5rem;
  font-weight: 600;
}

.hint {
  color: var(--color-text-muted);
}

.hint--error {
  color: #f7768e;
}

.stats {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(7rem, 1fr));
  gap: 0.75rem;
  margin-bottom: 2rem;
}

.stat {
  display: flex;
  flex-direction: column;
  gap: 0.3rem;
  padding: 0.9rem 1rem;
  border: 1px solid var(--color-border);
  border-radius: 0.5rem;
  transition: border-color 0.2s ease;
}

.stat:hover {
  border-color: rgba(255, 255, 255, 0.28);
}

.stat--warn {
  border-color: rgba(224, 175, 104, 0.5);
}

.stat--danger {
  border-color: rgba(247, 118, 142, 0.5);
}

.stat__value {
  font-size: 1.5rem;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}

.stat--warn .stat__value {
  color: #e0af68;
}

.stat--danger .stat__value {
  color: #f7768e;
}

.stat__label {
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.block {
  margin-bottom: 2rem;
}

.block__title {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  margin: 0 0 0.75rem;
  font-size: 1rem;
  font-weight: 600;
}

.block__more {
  font-size: 0.75rem;
  font-weight: 400;
  color: var(--color-accent);
}

.actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.6rem;
}

.action {
  padding: 0.45rem 1rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
  transition:
    color 0.2s ease,
    border-color 0.2s ease;
}

.action:hover {
  color: var(--color-accent);
  border-color: var(--color-accent);
}

.list {
  margin: 0;
  padding: 0;
  list-style: none;
}

.row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  padding: 0.5rem 0;
  border-bottom: 1px solid rgba(255, 255, 255, 0.05);
  font-size: 0.875rem;
}

.row__title {
  flex: 1;
  min-width: 10rem;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.row__title:hover {
  color: var(--color-accent);
}

.row__meta {
  font-size: 0.75rem;
  color: var(--color-text-muted);
  white-space: nowrap;
}

.badge {
  padding: 0.05rem 0.45rem;
  border: 1px solid var(--color-border);
  border-radius: 999px;
  font-size: 0.6875rem;
  color: var(--color-text-muted);
  white-space: nowrap;
}

.badge--on {
  border-color: rgba(122, 162, 247, 0.6);
  color: var(--color-accent);
}

.muted {
  margin: 0;
  font-size: 0.8125rem;
  line-height: 1.7;
  color: var(--color-text-muted);
}

.generated {
  margin: 0;
  font-size: 0.75rem;
  color: rgba(154, 160, 166, 0.7);
}
</style>
