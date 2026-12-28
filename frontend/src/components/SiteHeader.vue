<script setup lang="ts">
// 同板块使用 RouterLink，跨板块保留独立域名链接。窄屏将次要入口收进「更多」。
import { defineAsyncComponent, computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { ChevronDown } from '@lucide/vue'
import { RouterLink, useRoute } from 'vue-router'

import { cubePage } from '../utils/portal'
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
const PublicSearch = defineAsyncComponent(() => import('./PublicSearch.vue'))
const searchHint = /Mac|iPhone|iPad/.test(navigator.platform) ? '⌘ K' : 'Ctrl K'
const searching = ref(false)
function openSearch() {
  if (!site.modulesReady || searching.value || document.querySelector('dialog[open], [aria-modal=true]')) return
  expanded.value = false
  searching.value = true
}
function shortcut(event: KeyboardEvent) {
  if (event.defaultPrevented || event.isComposing || event.altKey || event.repeat) return
  if ((event.target as HTMLElement)?.closest?.('input, textarea, [contenteditable=true], select')) return
  if ((event.key.toLowerCase() === 'k' && (event.ctrlKey || event.metaKey)) ||
      (event.key === '/' && !event.ctrlKey && !event.metaKey)) {
    event.preventDefault()
    openSearch()
  }
}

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

const navItems = computed<NavItem[]>(() => {
  const m = site.modules
  if (!site.modulesReady) return []
  const items: NavItem[] = [
    { key: 'home', label: '首页', routes: ['home'], ...target('home', '/') },
  ]
  if (m.enable_portal) {
    items.push({ key: 'portal', label: '导航', routes: ['portal', 'cube'], ...target('home', '/portal') })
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

const searchPages = computed(() => {
  if (!site.modulesReady || !site.modules.enable_tools) return navItems.value
  return [...navItems.value, { label: cubePage.name, ...target('home', cubePage.url) }]
})

/** 首页在 www 子域名，始终用绝对地址。 */
const brandHref = computed(() => homeUrl('/'))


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

const compact = window.matchMedia('(max-width: 40rem)')
const narrow = ref(compact.matches)
const expanded = ref(false)
const more = ref<HTMLElement>()
const toggle = ref<HTMLButtonElement>()
const primary = computed(() => narrow.value
  ? navItems.value.filter(item => ['home', 'portal', 'blog'].includes(item.key))
  : navItems.value)
const overflow = computed(() => navItems.value.filter(item => !primary.value.includes(item)))

function changeLayout() {
  narrow.value = compact.matches
  expanded.value = false
}

function closeOutside(event: Event) {
  if (!more.value?.contains(event.target as Node)) expanded.value = false
}

function dismiss() {
  expanded.value = false
  toggle.value?.focus()
}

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

watch(navItems, setupCrossSubdomainHints, { immediate: true })

onMounted(() => {
  onScroll()
  window.addEventListener('keydown', shortcut)
  window.addEventListener('scroll', onScroll, { passive: true })
  compact.addEventListener('change', changeLayout)
  document.addEventListener('pointerdown', closeOutside)
  document.addEventListener('focusin', closeOutside)
})

onUnmounted(() => {
  window.removeEventListener('keydown', shortcut)
  window.removeEventListener('scroll', onScroll)
  compact.removeEventListener('change', changeLayout)
  document.removeEventListener('pointerdown', closeOutside)
  document.removeEventListener('focusin', closeOutside)
})
</script>

<template>
  <header
    class="site-header"
    :class="{ 'is-scrolled': scrolled, 'site-header--floating': floating }"
  >
    <div class="site-header__inner">
      <a class="site-header__brand" :href="brandHref">
        <svg class="site-header__mark" aria-hidden="true" viewBox="0 0 32 32" fill="none" stroke="currentColor" stroke-width="1.6">
          <circle cx="16" cy="16" r="13" />
          <path d="M4 21L11 13L17 20L21 16L28 22M7 25Q17 20 25 25" stroke-linejoin="round" />
          <path fill="currentColor" stroke="none" d="M20 5Q20 10 25 10Q20 10 20 15Q20 10 15 10Q20 10 20 5" />
        </svg>
        <span class="site-header__name">{{ site.config?.site_name ?? '清辞' }}</span>
      </a>

      <nav class="site-header__nav" aria-label="主导航">
        <template v-for="item in primary" :key="item.key">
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
        <div v-if="overflow.length" ref="more" class="more" @keydown.esc.stop="dismiss">
          <button ref="toggle" type="button" class="site-header__link more-toggle"
            :class="{ 'is-active': overflow.some(isActive) }"
            aria-controls="site-more" :aria-expanded="expanded" @click="expanded = !expanded">
            更多 <ChevronDown :size="13" aria-hidden="true" />
          </button>
          <Transition name="more-menu">
          <div v-show="expanded" id="site-more" class="more-panel">
            <component v-for="item in overflow" :key="item.key" :is="item.external ? 'a' : RouterLink"
              v-bind="item.external ? { href: item.href } : { to: item.href }"
              :aria-current="isActive(item) ? 'page' : undefined"
              @click="expanded = false">{{ item.label }}</component>
          </div>
          </Transition>
        </div>
        <button v-if="site.modulesReady" type="button" class="site-header__link site-header__search"
          aria-label="全站搜索" aria-keyshortcuts="Control+k Meta+k /" title="全站搜索 (Ctrl/⌘ + K)"
          :class="{ 'is-active': route.name === 'blog-search' }" @click="openSearch">
          <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true">
            <circle cx="10" cy="10" r="7" /><path d="m15 15 6 6" />
          </svg>
          <kbd aria-hidden="true">{{ searchHint }}</kbd>
        </button>
      </nav>
      <PublicSearch v-if="searching" :pages="searchPages" @close="searching = false" />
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

.site-header__mark { flex:none; color:var(--color-accent); width:1.85rem; height:1.85rem; }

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
  cursor:pointer; border:0; background:none;
  display: grid;
  place-items: center;
  min-height: 2.75rem;
}

@media (min-width:40.01rem) and (max-width:45rem) {
  .site-header__link { padding-inline:.48rem; }
  .site-header__brand { font-size:1rem; }
}
@media (max-width: 40rem) {
  .site-header .site-header__inner {
    gap: 0.7rem;
    padding: var(--space-2) var(--space-3);
  }
  .site-header__mark { width:1.35rem; height:1.35rem; }
  .site-header__brand { gap:.3rem; }
  .site-header__brand { font-size: 1rem; }
  .site-header__nav { gap: 0; font-size: 0.825rem; }
  .site-header__link {
    display: grid;
    place-items: center;
    min-width:clamp(2.55rem, 11.6vw, 3rem);
    min-height: 2.75rem;
    padding: 0;
  }
  .site-header__link.is-active::after { inset-inline: 20%; }
  .more { position: relative; }
  .more-toggle {
    display: flex;
    justify-content: center;
    gap: 0.15rem;
    border: 0;
    background: transparent;
    cursor: pointer;
  }
  .more-toggle[aria-expanded=true] svg { transform: rotate(180deg); }
  .more-panel {
    max-height:calc(100dvh - 5rem); overflow-y:auto; overscroll-behavior:contain;
    position: absolute;
    top: calc(100% + 0.35rem);
    right: 0;
    min-width: 8rem;
    padding: 0.35rem;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-surface-elevated);
    box-shadow: var(--shadow-popover);
  }
  .more-panel a {
    display: flex;
    align-items: center;
    min-height: 2.75rem;
    padding-inline: 1rem;
    border-radius: var(--radius-sm);
  }
  .more-panel a:hover, .more-panel a[aria-current] {
    color: var(--color-accent);
    background: var(--color-accent-soft);
  }
}
@media (max-width: 23rem) { .site-header__mark { display:none; } }
@media (max-width: 26rem) {
  .site-header__brand { font-size: .875rem; }
  .site-header__nav { font-size:.8rem; gap:.05rem; }
  .site-header__link { min-width:clamp(2.4rem,11vw,2.75rem); }
  .site-header .site-header__inner { gap:.35rem; padding-inline:.55rem; }
}

.site-header__link.is-active { color:var(--color-accent); }
.site-header__link { display:inline-flex; align-items:center; justify-content:center; min-height:2.75rem; }
@media(min-width:40.01rem) {
  .site-header__search { margin-left:.8rem; width:2.75rem; border-radius:50%; background:var(--color-hover); }
  .site-header__search:hover { color:var(--color-accent); }
  .site-header__search.is-active::after { display:none; }
}
@media(prefers-reduced-motion:no-preference) {
  .site-header__link.is-active::after { animation:underline .32s var(--ease-out); }
  .more-toggle svg, .site-header__mark { transition:transform .25s var(--ease-out); }
  .site-header__brand:hover .site-header__mark { transform:translateY(-2px); }
  .more-menu-enter-active, .more-menu-leave-active { transition:transform .2s var(--ease-out),opacity .16s; }
  .more-menu-enter-from, .more-menu-leave-to { opacity:0; transform:translateY(-6px); }
}
@keyframes underline { from { transform:scaleX(.15); opacity:0; } }
.site-header__search kbd { display:none; }
@media(min-width:52rem) {
  .site-header__search { width:auto; gap:.6rem; border-radius:var(--radius-pill); }
  .site-header__search kbd { display:block; font:inherit; font-size:.74rem; }
}
</style>
