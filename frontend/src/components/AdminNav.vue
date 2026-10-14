<script setup lang="ts">
/**
 * 后台各页共用的导航。
 *
 * 做成**悬浮玻璃胶囊条**，与前台悬浮导航同一套语言：
 * 半透明底 + 背景模糊 + 圆角，当前项用主色底纹标出。
 *
 * 后台**不再显示前台导航**（见 `ContentPage.vue`），因此本导航就是页面顶部的
 * sticky 元素，`top` 直接取 `0.85rem`（与前台导航原先的位置一致，视觉统一），
 * 不需要再叠加任何头部高度。
 */
import { areaPath } from '../utils/nav'

const links = [
  { path: '/dashboard', label: '仪表盘' },
  { path: '/posts', label: '文章' },
  { path: '/taxonomy', label: '标签分类' },
  { path: '/shares', label: '动态' },
  { path: '/exams', label: '考试' },
  { path: '/todos', label: '待办' },
  { path: '/notes', label: '笔记' },
  { path: '/settings', label: '站点' },
  { path: '/security', label: '安全' },
]
</script>

<template>
  <nav class="admin-nav">
    <RouterLink
      v-for="link in links"
      :key="link.path"
      class="admin-nav__link"
      :to="areaPath('admin', link.path)"
    >
      {{ link.label }}
    </RouterLink>
  </nav>
</template>

<style scoped>
.admin-nav {
  position: sticky;
  /* 后台没有前台导航，本导航即页面顶部的 sticky 元素，无需叠加别的高度 */
  top: 0.85rem;
  z-index: 20;
  display: flex;
  flex-wrap: wrap;
  gap: 0.2rem;
  margin-bottom: 1.25rem;
  padding: 0.3rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-pill);
  background: var(--color-glass-nav);
  box-shadow: var(--shadow-card);
  backdrop-filter: blur(var(--glass-blur)) saturate(var(--glass-saturate));
  -webkit-backdrop-filter: blur(var(--glass-blur)) saturate(var(--glass-saturate));
}

.admin-nav__link {
  padding: 0.3rem 0.75rem;
  border-radius: var(--radius-pill);
  font-size: 0.8125rem;
  color: var(--color-text-muted);
  transition:
    color 0.2s ease,
    background 0.2s ease;
}

.admin-nav__link:hover {
  color: var(--color-text);
  background: var(--color-surface-soft);
}

.admin-nav__link.router-link-active {
  color: var(--color-accent);
  background: var(--color-accent-soft);
}
</style>
