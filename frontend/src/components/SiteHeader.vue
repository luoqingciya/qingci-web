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
import { useRoute } from 'vue-router'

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
const navItems = computed<NavItem[]>(() => [
  // 详情页与搜索页都归在「文章」下：它们是文章板块的延伸，归档单列
  { key: 'home', label: '首页', routes: ['home'], ...target('home', '/') },
  {
    key: 'blog',
    label: '文章',
    routes: ['blog', 'blog-post', 'blog-search'],
    ...target('blog'),
  },
  { key: 'share', label: '动态', routes: ['share'], ...target('share') },
  {
    key: 'archive',
    label: '归档',
    routes: ['blog-archive', 'blog-archive-year'],
    ...target('blog', '/archive'),
  },
  { key: 'about', label: '关于', routes: ['about'], ...target('home', '/about') },
])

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
onMounted(() => {
  onScroll()
  window.addEventListener('scroll', onScroll, { passive: true })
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
    <a class="site-header__brand" :href="brandHref">
      <span class="site-header__mark" aria-hidden="true"></span>
      <span class="site-header__name">{{ site.config?.site_name ?? '清辞' }}</span>
    </a>

    <nav class="site-header__nav">
      <template v-for="item in navItems" :key="item.key">
        <a
          v-if="item.external"
          class="site-header__link"
          :class="{ 'is-active': isActive(item) }"
          :href="item.href"
        >
          {{ item.label }}
        </a>
        <RouterLink
          v-else
          class="site-header__link"
          :class="{ 'is-active': isActive(item) }"
          :to="item.href"
        >
          {{ item.label }}
        </RouterLink>
      </template>
    </nav>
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
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  width: 100%;
  max-width: var(--content-max);
  margin: 0 auto;
  padding: 1rem 0.25rem;
  border-bottom: 1px solid transparent;
  transition:
    background 0.2s ease,
    border-color 0.2s ease;
}

/* 滚动后：玻璃底 + 分割线。只在这一刻使用 backdrop-filter——
   它与内容重叠，需要透出下层的模糊；静止时没有重叠，不必付出这个开销。 */
.site-header.is-scrolled {
  border-bottom-color: var(--color-border-soft);
  border-radius: 0 0 var(--radius-md) var(--radius-md);
  background: var(--color-glass-nav);
  box-shadow: var(--shadow-popover);
  backdrop-filter: blur(var(--glass-blur, 16px)) saturate(1.3);
  -webkit-backdrop-filter: blur(var(--glass-blur, 16px)) saturate(1.3);
}

/* hero 首页场景：导航叠在全屏大图上，不做 sticky（否则会随 hero 一起滚走后又粘住） */
.site-header--floating {
  position: absolute;
  top: 0;
  left: 50%;
  transform: translateX(-50%);
  margin: 0;
  padding: 1.15rem 0.25rem;
}

.site-header__brand {
  display: inline-flex;
  align-items: center;
  gap: 0.55rem;
  font-size: 1.0625rem;
  font-weight: 600;
  letter-spacing: 0.01em;
}

/* 品牌印：方形印章造型，替代原先无语义的圆点。
   刻意**不放具体文字**：站点名可在后台配置，写死「清」字会在改名后自相矛盾。
   圆角方块在小尺寸下比圆形更容易辨认，渐变与主按钮同源，不引入新颜色。 */
.site-header__mark {
  width: 0.85rem;
  height: 0.85rem;
  border-radius: var(--radius-xs);
  background: var(--gradient-accent);
  box-shadow: inset 0 0 0 1px var(--color-sheen);
}

/* 站名用实色，不再做渐变文字。
   渐变文字在小字号下会因为笔画边缘的抗锯齿而发糊，且与主按钮抢注意力；
   品牌色由左侧的印章承担，一个元素用一次就够。 */
.site-header__name {
  color: var(--color-text);
}

.site-header__nav {
  display: flex;
  flex-wrap: wrap;
  gap: 0.15rem;
  font-size: var(--text-sm);
}

.site-header__link {
  position: relative;
  padding: 0.4rem 0.7rem;
  border-radius: var(--radius-sm);
  color: var(--color-text-muted);
  transition:
    color 0.16s ease,
    background 0.16s ease;
}

.site-header__link:hover {
  color: var(--color-text);
  background: rgba(255, 255, 255, 0.04);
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

/* 窄屏：导航横向滚动，避免换行把顶栏撑成两行 */
@media (max-width: 34rem) {
  .site-header {
    justify-content: flex-start;
    padding: 0.75rem 0.25rem;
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
