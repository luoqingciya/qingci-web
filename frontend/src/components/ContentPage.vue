<script setup lang="ts">
/**
 * 内容页外壳：顶部站点标识 + 板块导航，底部页脚。
 *
 * 导航需要区分**同板块**与**跨板块**：
 * - 同板块用 RouterLink（SPA 内跳转，不刷新页面）；
 * - 跨板块必须用绝对地址——生产环境各板块在不同子域名，相对路径会 404。
 *
 * 因此组件接收 `area` 参数标明自己当前所处的板块。
 */
import { computed } from 'vue'

import SiteFooter from './SiteFooter.vue'
import QuickNoteDialog from './QuickNoteDialog.vue'
import { useSiteStore } from '../stores/site'
import { areaPath, areaUrl, homeUrl } from '../utils/nav'

type Area = 'blog' | 'share' | 'admin'

const props = withDefaults(defineProps<{ area?: Area }>(), { area: 'blog' })

const site = useSiteStore()

interface NavItem {
  key: string
  label: string
  external: boolean
  href: string
}

/** 同板块走 RouterLink，跨板块走绝对地址。 */
function target(
  area: Exclude<Area, never> | 'home',
  path = '/',
): { external: boolean; href: string } {
  if (area === 'home') return { external: true, href: homeUrl(path) }
  if (props.area === area) return { external: false, href: areaPath(area, path) }
  return { external: true, href: areaUrl(area, path) }
}

const navItems = computed<NavItem[]>(() => [
  { key: 'blog', label: '文章', ...target('blog') },
  { key: 'share', label: '动态', ...target('share') },
  { key: 'archive', label: '归档', ...target('blog', '/archive') },
  { key: 'about', label: '关于', ...target('home', '/about') },
  { key: 'admin', label: '后台', ...target('admin') },
])

/** 首页在 www 子域名，始终用绝对地址。 */
const brandHref = computed(() => homeUrl('/'))
</script>

<template>
  <div class="shell">
    <header class="shell__header">
      <a class="shell__brand" :href="brandHref">
        {{ site.config?.site_name ?? 'qingci-web' }}
      </a>

      <nav class="shell__nav">
        <template v-for="item in navItems" :key="item.key">
          <a v-if="item.external" class="shell__link" :href="item.href">
            {{ item.label }}
          </a>
          <RouterLink v-else class="shell__link" :to="item.href">
            {{ item.label }}
          </RouterLink>
        </template>
      </nav>
    </header>

    <main class="shell__main">
      <slot />
    </main>

    <!-- 后台任意页面都可用 Ctrl/⌘ + K 唤起快速笔记（规划书 10.2） -->
    <QuickNoteDialog v-if="props.area === 'admin'" />

    <SiteFooter :config="site.config" />
  </div>
</template>

<style scoped>
.shell {
  display: flex;
  flex-direction: column;
  min-height: 100vh;
}

.shell__header {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 1rem;
  max-width: 52rem;
  margin: 0 auto;
  padding: 2rem 1.25rem 1.5rem;
  width: 100%;
}

.shell__brand {
  font-size: 1.125rem;
  font-weight: 600;
  letter-spacing: 0.03em;
}

.shell__nav {
  display: flex;
  flex-wrap: wrap;
  gap: 1.25rem;
  font-size: 0.875rem;
}

.shell__link {
  color: rgba(232, 234, 237, 0.72);
  transition: color 0.2s ease;
}

.shell__link:hover,
.shell__link.router-link-active {
  color: var(--color-text);
}

.shell__main {
  flex: 1;
  width: 100%;
  max-width: 52rem;
  margin: 0 auto;
  padding: 0 1.25rem 3rem;
}
</style>
