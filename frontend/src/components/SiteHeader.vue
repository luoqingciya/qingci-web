<script setup lang="ts">
/**
 * 全站统一导航（悬浮玻璃胶囊条）。
 *
 * **所有公开页面共用同一条导航**：首页、关于、文章、动态、归档都显示它，
 * 菜单项固定为「首页 / 文章 / 动态 / 归档 / 关于」，当前项高亮。
 * 首页与关于页从 ContentPage 那里拿不到外壳（它们是整屏 hero 布局），
 * 因此这条导航抽成独立组件，两处都引用它，避免出现两套菜单。
 *
 * 导航需要区分**同板块**与**跨板块**：
 * - 同板块用 RouterLink（SPA 内跳转，不刷新页面）；
 * - 跨板块必须用绝对地址——生产环境各板块在不同子域名，相对路径会 404。
 * 因此组件接收 `area` 参数标明自己当前所处的板块。
 *
 * 视觉是**悬浮**的：`position: sticky` + 四周留白 + 大圆角 + 背景模糊，
 * 滚动后略微加深，避免内容从它下面穿过时看着糊在一起。
 *
 * **刻意不放「后台」入口**：后台是单账号私有区域，前台导航里出现「后台」二字
 * 等于对所有访客广播管理入口。进入后台靠直接访问 `/admin`（本地路径前缀）
 * 或 `admin` 子域名（生产）。
 */
import { computed, onMounted, onUnmounted, ref } from 'vue'

import { useSiteStore } from '../stores/site'
import { areaPath, areaUrl, homeUrl } from '../utils/nav'

type Area = 'blog' | 'share' | 'admin'

const props = withDefaults(
  defineProps<{
    /** 当前所处板块；决定哪些菜单项用 RouterLink（同板块）而非绝对地址 */
    area?: Area
    /** 首页 hero 场景：贴在页面顶部、去掉外边距，不参与 sticky */
    floating?: boolean
  }>(),
  { area: 'blog', floating: false },
)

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
 * 前台导航项（固定五项，顺序固定）。
 *
 * - 首页 → www 区 `/`
 * - 文章 → blog 区 `/`
 * - 动态 → share 区 `/`
 * - 归档 → blog 区 `/archive`
 * - 关于 → www 区 `/about`
 */
const navItems = computed<NavItem[]>(() => [
  { key: 'home', label: '首页', ...target('home', '/') },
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
 * 把导航**实测高度**写到 `:root` 的 `--shell-header-h`。
 *
 * 用途：后台页面同时存在两个 sticky 元素（本导航 + AdminNav），二级导航必须落在
 * 导航**下方**，因此需要知道导航的真实高度（窄屏换行会变高，硬编码迟早出错）。
 *
 * 为什么在这里测、而不是由父组件取本组件的 ref 测：
 * Vue 3 里**组件上的模板 ref 拿到的是组件实例，不是 DOM 元素**。父组件若写
 * `new ResizeObserver().observe(headerRef.value)` 会抛
 * `parameter 1 is not of type 'Element'`；而 `headerRef.value.offsetHeight`
 * 是 `undefined`，会把变量写成 "undefinedpx"（这个坑实际踩过）。
 * 导航自己知道自己多高，顺便上报，既准确又无需跨组件取 DOM。
 *
 * 写在 `:root` 上而非某个外壳元素上：AdminNav 是该外壳的后代，照样继承得到，
 * 且不依赖外层结构。
 */
const rootEl = ref<HTMLElement | null>(null)
let heightObserver: ResizeObserver | null = null

function reportHeight(): void {
  if (!rootEl.value) return
  document.documentElement.style.setProperty(
    '--shell-header-h',
    `${rootEl.value.offsetHeight}px`,
  )
}

onMounted(() => {
  onScroll()
  window.addEventListener('scroll', onScroll, { passive: true })

  reportHeight()
  if (rootEl.value && typeof ResizeObserver !== 'undefined') {
    heightObserver = new ResizeObserver(reportHeight)
    heightObserver.observe(rootEl.value)
  }
})

onUnmounted(() => {
  window.removeEventListener('scroll', onScroll)
  heightObserver?.disconnect()
  heightObserver = null
})
</script>

<template>
  <header
    ref="rootEl"
    class="site-header"
    :class="{ 'is-scrolled': scrolled, 'site-header--floating': floating }"
  >
    <a class="site-header__brand" :href="brandHref">
      <span class="site-header__mark" aria-hidden="true"></span>
      <span class="site-header__name">{{ site.config?.site_name ?? '清辞' }}</span>
    </a>

    <nav class="site-header__nav">
      <template v-for="item in navItems" :key="item.key">
        <a v-if="item.external" class="site-header__link" :href="item.href">
          {{ item.label }}
        </a>
        <RouterLink v-else class="site-header__link" :to="item.href">
          {{ item.label }}
        </RouterLink>
      </template>
    </nav>
  </header>
</template>

<style scoped>
.site-header {
  position: sticky;
  top: 0.85rem;
  z-index: 30;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  width: calc(100% - 2rem);
  max-width: var(--content-max);
  margin: 0.85rem auto 1.5rem;
  padding: 0.7rem 1.1rem;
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

.site-header.is-scrolled {
  background: var(--color-glass-nav-strong);
  box-shadow: var(--shadow-float);
}

/* hero 首页场景：导航叠在全屏大图上，不做 sticky（否则会随 hero 一起滚走后又粘住） */
.site-header--floating {
  position: absolute;
  top: 0.85rem;
  left: 50%;
  transform: translateX(-50%);
  margin: 0;
}

.site-header__brand {
  display: inline-flex;
  align-items: center;
  gap: 0.5rem;
  font-size: 1.125rem;
  font-weight: 600;
  letter-spacing: 0.02em;
}

/* 品牌点：主色渐变的小圆点，替代图标 */
.site-header__mark {
  width: 0.6rem;
  height: 0.6rem;
  border-radius: 50%;
  background: var(--gradient-accent);
  box-shadow: var(--shadow-glow);
}

.site-header__name {
  background: var(--gradient-accent);
  -webkit-background-clip: text;
  background-clip: text;
  color: transparent;
}

.site-header__nav {
  display: flex;
  flex-wrap: wrap;
  gap: 0.25rem;
  font-size: 0.9375rem;
}

.site-header__link {
  padding: 0.35rem 0.8rem;
  border-radius: var(--radius-pill);
  color: var(--color-text-muted);
  transition:
    color 0.2s ease,
    background 0.2s ease;
}

.site-header__link:hover {
  color: var(--color-text);
  background: var(--color-surface-soft);
}

.site-header__link.router-link-active {
  color: var(--color-accent);
  background: var(--color-accent-soft);
}

/* 窄屏：导航横向滚动，避免换行把玻璃条撑成两行 */
@media (max-width: 34rem) {
  .site-header {
    justify-content: flex-start;
  }

  .site-header__nav {
    flex-wrap: nowrap;
    overflow-x: auto;
    max-width: 100%;
    padding-bottom: 0.15rem;
    scrollbar-width: none;
  }

  .site-header__nav::-webkit-scrollbar {
    display: none;
  }

  .site-header__link {
    white-space: nowrap;
  }
}
</style>
