<script setup lang="ts">
/**
 * 内容页外壳：悬浮玻璃导航 + 内容区 + 页脚。
 *
 * 导航需要区分**同板块**与**跨板块**：
 * - 同板块用 RouterLink（SPA 内跳转，不刷新页面）；
 * - 跨板块必须用绝对地址——生产环境各板块在不同子域名，相对路径会 404。
 *
 * 因此组件接收 `area` 参数标明自己当前所处的板块。
 *
 * 导航是**悬浮**的：`position: sticky` + 四周留白 + 大圆角 + 背景模糊，
 * 视觉上与内容脱开；滚动后略微加深，避免内容从它下面穿过时看着糊在一起。
 */
import { computed, onMounted, onUnmounted, ref } from 'vue'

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

/**
 * 前台导航项。
 *
 * **刻意不放「后台」入口**：后台是单账号私有区域，前台导航里出现「后台」二字
 * 等于对所有访客广播管理入口。进入后台靠**直接访问** `/admin`（本地路径前缀）
 * 或 `admin` 子域名（生产），路由守卫会按登录态决定去初始化引导、登录页还是仪表盘。
 */
const navItems = computed<NavItem[]>(() => [
  { key: 'blog', label: '文章', ...target('blog') },
  { key: 'share', label: '动态', ...target('share') },
  { key: 'archive', label: '归档', ...target('blog', '/archive') },
  { key: 'about', label: '关于', ...target('home', '/about') },
])

/** 首页在 www 子域名，始终用绝对地址。 */
const brandHref = computed(() => homeUrl('/'))

// 滚动后给导航加一层更实的底：悬浮元素与滚动内容重叠时最容易看不清
const scrolled = ref(false)

function onScroll(): void {
  scrolled.value = window.scrollY > 8
}

/**
 * 头部实测高度写进 `--shell-header-h`。
 *
 * 后台页面在同一个外壳里还有二级导航（AdminNav），它也要悬浮。两个 sticky
 * 元素若用同一个 `top`，滚动时必然重叠——二级导航必须落在头部**下方**。
 * 头部高度随宽度换行而变（窄屏导航会折成两行），所以硬编码一个数字迟早会错，
 * 这里用 ResizeObserver 实测。
 */
const shellEl = ref<HTMLElement | null>(null)
const headerEl = ref<HTMLElement | null>(null)
let headerObserver: ResizeObserver | null = null

function syncHeaderHeight(): void {
  if (!shellEl.value || !headerEl.value) return
  shellEl.value.style.setProperty('--shell-header-h', `${headerEl.value.offsetHeight}px`)
}

onMounted(() => {
  onScroll()
  window.addEventListener('scroll', onScroll, { passive: true })

  syncHeaderHeight()
  if (headerEl.value && typeof ResizeObserver !== 'undefined') {
    headerObserver = new ResizeObserver(syncHeaderHeight)
    headerObserver.observe(headerEl.value)
  }
})

onUnmounted(() => {
  window.removeEventListener('scroll', onScroll)
  headerObserver?.disconnect()
  headerObserver = null
})
</script>

<template>
  <div ref="shellEl" class="shell">
    <header ref="headerEl" class="shell__header" :class="{ 'is-scrolled': scrolled }">
      <a class="shell__brand" :href="brandHref">
        <span class="shell__mark" aria-hidden="true"></span>
        <span class="shell__name">{{ site.config?.site_name ?? '清辞' }}</span>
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

/* ---------- 悬浮玻璃导航 ---------- */
.shell__header {
  position: sticky;
  top: 0.85rem;
  z-index: 30;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  width: calc(100% - 2rem);
  max-width: 52rem;
  margin: 0.85rem auto 1.5rem;
  padding: 0.55rem 0.9rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  background: var(--color-glass-nav);
  box-shadow: var(--shadow-card);
  backdrop-filter: blur(var(--glass-blur)) saturate(var(--glass-saturate));
  -webkit-backdrop-filter: blur(var(--glass-blur)) saturate(var(--glass-saturate));
  transition:
    background 0.25s ease,
    box-shadow 0.25s ease;
}

.shell__header.is-scrolled {
  background: var(--color-glass-nav-strong);
  box-shadow: var(--shadow-float);
}

.shell__brand {
  display: inline-flex;
  align-items: center;
  gap: 0.5rem;
  font-size: 1.0625rem;
  font-weight: 600;
  letter-spacing: 0.02em;
}

/* 品牌点：主色渐变的小圆点，替代图标 */
.shell__mark {
  width: 0.6rem;
  height: 0.6rem;
  border-radius: 50%;
  background: var(--gradient-accent);
  box-shadow: var(--shadow-glow);
}

.shell__name {
  background: var(--gradient-accent);
  -webkit-background-clip: text;
  background-clip: text;
  color: transparent;
}

.shell__nav {
  display: flex;
  flex-wrap: wrap;
  gap: 0.2rem;
  font-size: 0.875rem;
}

.shell__link {
  padding: 0.3rem 0.7rem;
  border-radius: var(--radius-pill);
  color: var(--color-text-muted);
  transition:
    color 0.2s ease,
    background 0.2s ease;
}

.shell__link:hover {
  color: var(--color-text);
  background: var(--color-surface-soft);
}

.shell__link.router-link-active {
  color: var(--color-accent);
  background: var(--color-accent-soft);
}

.shell__main {
  flex: 1;
  width: 100%;
  max-width: 52rem;
  margin: 0 auto;
  padding: 0 1.25rem 3rem;
}

/* 窄屏：导航横向滚动，避免换行把玻璃条撑成两行 */
@media (max-width: 34rem) {
  .shell__header {
    justify-content: flex-start;
  }

  .shell__nav {
    flex-wrap: nowrap;
    overflow-x: auto;
    max-width: 100%;
    padding-bottom: 0.15rem;
    scrollbar-width: none;
  }

  .shell__nav::-webkit-scrollbar {
    display: none;
  }

  .shell__link {
    white-space: nowrap;
  }
}
</style>
