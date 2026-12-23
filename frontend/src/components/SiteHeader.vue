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
import { RouterLink, useRoute } from 'vue-router'

import { useSiteStore } from '../stores/site'
import { areaPath, areaUrl, homeUrl } from '../utils/nav'

type Area = 'home' | 'blog' | 'share' | 'admin'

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
  /**
   * 哪些**路由名**算「在这个菜单项上」。
   *
   * 不能用 RouterLink 自带的 `router-link-active`：它是**前缀匹配**，
   * `to="/"` 会命中一切路由，于是 /about 上「首页 + 关于」同时亮、
   * /archive 上「文章 + 归档」同时亮。按路由名判定既精确又不用猜路径形状。
   */
  routes: string[]
}

/**
 * 同区域走 RouterLink（SPA 内跳转），跨区域走绝对地址——生产各区域在不同子域名，
 * 相对路径会 404。
 *
 * ⚠️ **必须先判「是否同区域」**。早期版本先判 `area === 'home'`，于是当调用方把
 * 首页的 area 误传成 `'blog'` 时，「文章/归档」被判为同区域而渲染成 RouterLink：
 * 「文章」在首页高亮（`to="/"` 命中）、「归档」跳到 `www.域名/archive`（无此路由 → 404）。
 */
function target(area: Area, path = '/'): { external: boolean; href: string } {
  if (props.area === area) return { external: false, href: areaPath(area, path) }
  return { external: true, href: area === 'home' ? homeUrl(path) : areaUrl(area, path) }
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
const navItems = computed<NavItem[]>(() => {
  const m = site.modules
  const items: NavItem[] = [
    { key: 'home', label: '首页', routes: ['home'], ...target('home', '/') },
  ]
  if (m.enable_portal) {
    items.push({ key: 'portal', label: '导航', routes: ['portal'], ...target('home', '/portal') })
  }
  if (m.enable_blog) {
    items.push({
      key: 'blog',
      label: '文章',
      routes: ['blog', 'blog-post'],
      ...target('blog'),
    })
  }
  if (m.enable_share) {
    items.push({ key: 'share', label: '动态', routes: ['share'], ...target('share') })
  }
  if (m.enable_blog) {
    items.push({
      key: 'archive',
      label: '归档',
      routes: ['blog-archive', 'blog-archive-year'],
      ...target('blog', '/archive'),
    })
  }
  items.push({ key: 'about', label: '关于', routes: ['about'], ...target('home', '/about') })
  return items
})

/** 首页在 www 子域名，始终用绝对地址。 */
const brandHref = computed(() => homeUrl('/'))
const search = computed(() => target('blog', '/search'))

const route = useRoute()

/** 当前菜单项是否命中（按路由名，见 NavItem.routes 的说明）。 */
function isActive(item: NavItem): boolean {
  return item.routes.includes(String(route.name ?? ''))
}

// 滚动后给导航加一层更实的底：悬浮元素与滚动内容重叠时最容易看不清
const scrolled = ref(false)

function onScroll(): void {
  scrolled.value = window.scrollY > 8
}

/**
 * 这里**刻意不做**高度上报。
 *
 * 曾经把导航实测高度写进 `:root` 的 `--shell-header-h`，供后台的 AdminNav 计算
 * sticky 偏移（两个 sticky 元素不能共用同一个 `top`）。现在后台**不再显示前台导航**
 * （见 `ContentPage.vue`），AdminNav 就是页面顶部的 sticky 元素，直接取 `top: 0.85rem`
 * 即可，那个变量失去了唯一消费者。
 *
 * 顺带记一条 Vue 3 的语义（当时踩过）：**组件上的模板 ref 拿到的是组件实例，不是
 * DOM 元素**——`el.value.offsetHeight` 是 `undefined`，
 * `new ResizeObserver().observe(el.value)` 抛 `parameter 1 is not of type 'Element'`。
 * 需要子组件 DOM 时让子组件自己测量或 `defineExpose` 根元素，不要跨组件取 DOM。
 */
const prefetchedUrls = new Set<string>()

/** 悬停/聚焦跨子域导航项时预取目标文档（兜底不支持 Speculation Rules 的浏览器）。 */
function prefetchExternal(href: string): void {
  if (prefetchedUrls.has(href)) return
  prefetchedUrls.add(href)
  const link = document.createElement('link')
  link.rel = 'prefetch'
  link.href = href
  link.as = 'document'
  document.head.appendChild(link)
}

/**
 * 为兄弟子域（www / blog / share）注入 preconnect 与 Speculation Rules，
 * 提前完成 DNS/TCP/TLS 握手并在鼠标悬停导航时预取目标 HTML，显著降低跨子域切换延迟。
 */
function setupCrossSubdomainHints(): void {
  const currentOrigin = window.location.origin
  const externalHrefs = navItems.value
    .filter((item) => item.external && item.href.startsWith('http'))
    .map((item) => item.href)

  const siblingOrigins = new Set<string>()
  for (const href of externalHrefs) {
    try {
      const origin = new URL(href).origin
      if (origin !== currentOrigin) siblingOrigins.add(origin)
    } catch {
      // 忽略非法 URL
    }
  }

  for (const origin of siblingOrigins) {
    if (document.head.querySelector(`link[data-qingci-preconnect="${origin}"]`)) continue
    const dns = document.createElement('link')
    dns.rel = 'dns-prefetch'
    dns.href = origin
    document.head.appendChild(dns)

    const pre = document.createElement('link')
    pre.rel = 'preconnect'
    pre.href = origin
    pre.crossOrigin = ''
    pre.dataset.qingciPreconnect = origin
    document.head.appendChild(pre)
  }

  // Chrome/Edge 原生 Speculation Rules：鼠标悬停时预取同站跨子域页面
  if (
    externalHrefs.length > 0 &&
    HTMLScriptElement.supports?.('speculationrules') &&
    !document.head.querySelector('script[data-qingci-speculation]')
  ) {
    const script = document.createElement('script')
    script.type = 'speculationrules'
    script.dataset.qingciSpeculation = '1'
    script.textContent = JSON.stringify({
      prefetch: [{ source: 'list', urls: externalHrefs, eagerness: 'moderate' }],
    })
    document.head.appendChild(script)
  }
}

onMounted(() => {
  onScroll()
  window.addEventListener('scroll', onScroll, { passive: true })
  setupCrossSubdomainHints()
})

onUnmounted(() => {
  window.removeEventListener('scroll', onScroll)
})
</script>

<template>
  <header
    class="site-header"
    :class="{ 'is-scrolled': scrolled, 'site-header--floating': floating }"
  >
    <div class="site-header__inner">
      <a class="site-header__brand" :href="brandHref">
        <span class="site-header__mark" aria-hidden="true"></span>
        <span class="site-header__name">{{ site.config?.site_name ?? '清辞' }}</span>
      </a>

      <nav class="site-header__nav" aria-label="主导航">
        <template v-for="item in navItems" :key="item.key">
          <a
            v-if="item.external"
            class="site-header__link"
            :class="{ 'is-active': isActive(item) }"
            :aria-current="isActive(item) ? 'page' : undefined"
            :href="item.href"
            @pointerenter="prefetchExternal(item.href)"
            @focus="prefetchExternal(item.href)"
          >
            {{ item.label }}
          </a>
          <RouterLink
            v-else
            class="site-header__link"
            :class="{ 'is-active': isActive(item) }"
            :aria-current="isActive(item) ? 'page' : undefined"
            :to="item.href"
          >
            {{ item.label }}
          </RouterLink>
        </template>
        <component :is="search.external ? 'a' : RouterLink"
          class="site-header__link site-header__search"
          v-bind="search.external ? { href: search.href } : { to: search.href }"
          aria-label="搜索文章" title="搜索文章" :aria-current="route.name === 'blog-search' ? 'page' : undefined"
          :class="{ 'is-active': route.name === 'blog-search' }">
          <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true">
            <circle cx="10" cy="10" r="7" /><path d="m15 15 6 6" />
          </svg>
        </component>
      </nav>
    </div>
  </header>
</template>

<style scoped>
/*
 * 通栏顶栏，不是悬浮胶囊。
 *
 * 改版前这里是「四周留白的玻璃胶囊」：与后台导航、按钮、筛选标签共用同一种
 * 胶囊形状，全站因此只有一种形状语言，层级无从建立。现在导航退成一条
 * **透明的通栏**，只在滚动后浮出一层玻璃底与细分割线——它是页面的边框，
 * 不再是一个抢眼的组件。
 */
.site-header {
  position: sticky;
  top: 0;
  z-index: var(--z-nav, 30);
  width: 100%;
  border-bottom: 1px solid transparent;
  transition:
    background-color 0.2s var(--ease-out),
    border-color 0.2s var(--ease-out),
    box-shadow 0.2s var(--ease-out);
}

.site-header__inner {
  display: flex;
  flex-wrap: nowrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-4);
  width: 100%;
  max-width: calc(var(--content-max) + 2rem);
  margin: 0 auto;
  padding: var(--space-4) 1rem;
}

/* 滚动后：通栏毛玻璃底 + 底部分割线 */
.site-header.is-scrolled {
  border-bottom-color: var(--color-border-soft);
  background: var(--color-glass-nav);
  box-shadow: var(--shadow-popover);
  backdrop-filter: blur(var(--glass-blur, 16px)) saturate(1.3);
  -webkit-backdrop-filter: blur(var(--glass-blur, 16px)) saturate(1.3);
}

/* hero 首页场景：导航叠在全屏大图上，不做 sticky（否则会随 hero 一起滚走后又粘住） */
.site-header--floating {
  position: absolute;
  top: 0;
  right: 0;
  left: 0;
  margin: 0;
}

.site-header--floating .site-header__inner {
  padding: var(--space-5) var(--space-4);
}

.site-header__brand {
  display: inline-flex;
  min-width: 0;
  align-items: center;
  gap: 0.6rem;
  font-size: 1.25rem;
  font-weight: 700;
  letter-spacing: -0.02em;
}

.site-header__mark {
  width: 0.9rem;
  height: 0.9rem;
  border-radius: var(--radius-xs);
  background: var(--gradient-accent);
  box-shadow: inset 0 0 0 1px var(--color-sheen);
}

.site-header__name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--color-text);
}

.site-header__nav {
  display: flex;
  flex-wrap: nowrap;
  align-items: center;
  gap: var(--space-1);
  font-size: var(--text-sm);
}

.site-header__link {
  position: relative;
  padding: 0.42rem 0.75rem;
  border-radius: var(--radius-sm);
  color: var(--color-text-muted);
  white-space: nowrap;
  transition:
    color 0.18s var(--ease-out),
    background-color 0.18s var(--ease-out);
}

.site-header__link:hover {
  color: var(--color-text);
  background: var(--color-hover);
}

/* 当前项：文字提亮 + 底部 2px 主色短线。
   不用底色块——底色块会与按钮、标签的选中态混淆，且在小尺寸下像「按下的按钮」。 */
.site-header__link.is-active {
  color: var(--color-text);
}

.site-header__link.is-active::after {
  content: '';
  position: absolute;
  right: 0.7rem;
  bottom: 0.05rem;
  left: 0.7rem;
  height: 2px;
  border-radius: 2px;
  background: var(--gradient-accent);
}

.site-header__search {
  display: grid;
  place-items: center;
  min-height: 2.75rem;
}

@media (max-width: 34rem) {
  .site-header .site-header__inner {
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
  }
  .site-header__mark { display: none; }
  .site-header__brand { font-size: var(--text-lg); }
  .site-header__nav {
    flex: 1;
    justify-content: space-between;
    gap: 0;
    min-width: min(74vw, 21rem);
  }
  .site-header__link {
    display: grid;
    place-items: center;
    flex: 1;
    padding: 0;
    min-height: 2.75rem;
  }
  .site-header__link.is-active::after { inset-inline: 20%; }
}
@media (max-width: 21rem) {
  .site-header__nav { font-size: var(--text-xs); }
}
</style>
