<script setup lang="ts">
/**
 * 后台仪表盘（规划书 10.4）：登录后的落地页。
 *
 * 聚合最近文章（含草稿）、最近动态、待办统计、待评判答卷与快捷入口。
 *
 * **统计口径**：所有数字都是**本次请求实时计算**的，不是缓存快照，
 * 因此 `generated_at` 的含义就是「统计截至时间」，页面上如实这么写。
 * 待评判 > 0 时给出醒目入口并提示统计为暂定值（主观题未计分）。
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

      <!-- 待评判考试：有积压时给醒目入口，无积压时保持平静 -->
      <section class="block">
        <h2 class="block__title">
          待评判考试
          <RouterLink class="block__more" :to="areaPath('admin', '/exams')">考试管理</RouterLink>
        </h2>
        <RouterLink
          v-if="data.pending_reviews > 0"
          class="review review--pending"
          :to="areaPath('admin', '/exams')"
        >
          <span class="review__dot" aria-hidden="true"></span>
          <span class="review__count">{{ data.pending_reviews }}</span>
          <span class="review__text">
            份答卷等待人工评判，主观题尚未计分，统计结果为<strong>暂定值</strong>。
          </span>
          <span class="review__go">去评判 →</span>
        </RouterLink>
        <p v-else class="muted">
          <span class="review__ok">✓</span> 没有待评判的答卷。
        </p>
      </section>

      <p class="generated">
        统计截至 {{ formatDateTime(data.generated_at) }}（本次打开时实时重新计算）
      </p>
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
  color: var(--color-danger);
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
  border-radius: var(--radius);
  transition: border-color 0.2s ease;
}

.stat:hover {
  border-color: var(--color-border-strong);
}

.stat--warn {
  border-color: var(--color-warn-soft);
}

.stat--danger {
  border-color: var(--color-danger-soft);
}

.stat__value {
  font-size: 1.5rem;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}

.stat--warn .stat__value {
  color: var(--color-warn);
}

.stat--danger .stat__value {
  color: var(--color-danger);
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
  border-radius: var(--radius-sm);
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
  border-bottom: 1px solid var(--color-border-soft);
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
  font-size: 0.6875rem;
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
  color: var(--color-text-muted);
}

/* 待评判卡片：沿用面板玻璃底，左侧一条警示色 */
.review {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  padding: 0.85rem 1rem;
  font-size: 0.875rem;
  transition: border-color 0.2s ease;
}

.review--pending {
  border-color: var(--color-warn-soft);
}

.review--pending:hover {
  border-color: var(--color-warn);
}

.review__dot {
  width: 0.5rem;
  height: 0.5rem;
  border-radius: 50%;
  background: var(--color-danger);
  box-shadow: 0 0 8px 1px var(--color-danger-soft);
  flex-shrink: 0;
}

.review__count {
  font-size: 1.25rem;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  color: var(--color-warn);
}

.review__text {
  flex: 1;
  min-width: 12rem;
  color: var(--color-text-muted);
  line-height: 1.6;
}

.review__text strong {
  color: var(--color-text);
}

.review__go {
  color: var(--color-accent);
  white-space: nowrap;
}

.review__ok {
  margin-right: 0.3rem;
  color: var(--color-ok);
}
</style>
