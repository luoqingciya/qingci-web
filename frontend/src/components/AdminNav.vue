<script setup lang="ts">
/**
 * 后台各页共用的导航。
 *
 * 做成**悬浮玻璃胶囊条**，与前台悬浮导航同一套语言：
 * 半透明底 + 背景模糊 + 圆角，当前项用主色底纹标出。
 *
 * 它自己也是 `sticky` 的，但**必须落在前台头部下方**——后台页面同时存在
 * 两个 sticky 元素（外壳头部 + 本导航），用同一个 `top` 会重叠。
 * 偏移量取外壳头部实测高度（由 ContentPage 写入 `--shell-header-h`）。
 */
import { areaPath } from '../utils/nav'

const links = [
  { path: '/dashboard', label: '仪表盘' },
  { path: '/posts', label: '文章' },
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
  /* 外壳头部 sticky 在 0.85rem，底部落在 0.85rem + 头部高度；再留 0.6rem 间隙。
     `--shell-header-h` 由 ContentPage 实测写入，取不到时退回 3rem。 */
  top: calc(0.85rem + var(--shell-header-h, 3rem) + 0.6rem);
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
