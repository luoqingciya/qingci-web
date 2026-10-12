<script setup lang="ts">
/** 后台各页共用的顶部导航，避免每个页面各写一套链接。 */
import { areaPath } from '../utils/nav'

const links = [
  { path: '/dashboard', label: '仪表盘' },
  { path: '/posts', label: '文章' },
  { path: '/shares', label: '动态' },
  { path: '/exams', label: '考试' },
  { path: '/todos', label: '待办' },
  { path: '/notes', label: '笔记' },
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
  display: flex;
  flex-wrap: wrap;
  gap: 0.25rem;
  margin-bottom: 1.5rem;
  padding-bottom: 0.75rem;
  border-bottom: 1px solid rgba(255, 255, 255, 0.08);
}

.admin-nav__link {
  padding: 0.3rem 0.7rem;
  border-radius: 0.375rem;
  font-size: 0.8125rem;
  color: rgba(232, 234, 237, 0.6);
  transition:
    color 0.2s ease,
    background 0.2s ease;
}

.admin-nav__link:hover {
  color: var(--color-text);
  background: rgba(255, 255, 255, 0.04);
}

.admin-nav__link.router-link-active {
  color: var(--color-accent);
  background: rgba(122, 162, 247, 0.1);
}
</style>
