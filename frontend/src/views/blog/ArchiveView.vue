<script setup lang="ts">
/**
 * 归档（规划书 8.3）。
 *
 * **布局演进**：原来是「点年份才加载该年文章」，所以进页面看到的是一排胶囊加一大片
 * 空白——默认态是空的。现在改为**默认全部展开**：年份胶囊变成滚动锚点，宽屏下左侧
 * 常驻一列年份、滚动时自动高亮当前年；窄屏退化为顶部横向胶囊条。
 *
 * 数据来自 `/blog/archive/all`（一次给全部年份）。**不能**逐年调
 * `/blog/archive/{year}`——那会变成「有几年就发几次请求」，首屏要等最慢的那个。
 *
 * 旧链接 `/archive/2026` 仍然可用：进入后自动滚到那一年。
 */
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'

import { fetchArchiveGrouped } from '../../api/blog'
import type { ArchiveGroup } from '../../api/types'
import ContentPage from '../../components/ContentPage.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { formatMonthDay } from '../../utils/format'
import { areaPath } from '../../utils/nav'

const route = useRoute()

const groups = ref<ArchiveGroup[]>([])
const loading = ref(true)
const activeYear = ref<number | null>(null)

const totalPosts = computed(() => groups.value.reduce((sum, group) => sum + group.total, 0))

/** 旧链接 `/archive/2026` 带过来的年份。 */
const requestedYear = computed(() => {
  const raw = route.params.year
  return raw ? Number(raw) : null
})

function postPath(slug: string): string {
  return areaPath('blog', `/${slug}`)
}

function yearAnchor(year: number): string {
  return `year-${year}`
}

// ---------------- 滚动高亮 ----------------

/** 判定线：悬浮导航下沿再往下一点。顶部越过它的**最后一个**分组就是「当前」。 */
const ACTIVE_LINE = 120

let rafId = 0

/**
 * 这里用 scroll + rAF，而不是 `PostToc.vue` 那套 IntersectionObserver。
 *
 * 取舍不同：目录里「取第一个可见标题」够用，而归档的分组很长——滚到某一年时，
 * 上一年**仍有部分留在视口里**，按「可见集合取第一个」会一直高亮上一年。
 * 改成「顶部已越过判定线的最后一个分组」，语义明确、无歧义。
 * 分组只有几个，每次读 N 个 rect 的代价可以忽略。
 */
function pickActive(): void {
  if (!groups.value.length) return

  // 已经滚到底：最后的分组可能**永远越不过判定线**（它下面再没有内容可滚了），
  // 此时直接高亮它，否则会出现「都到底了、导航还停在上一年的」错觉。
  const atBottom =
    window.scrollY + window.innerHeight >= document.documentElement.scrollHeight - 2
  if (atBottom) {
    activeYear.value = groups.value[groups.value.length - 1]?.year ?? activeYear.value
    return
  }

  let current = groups.value[0]?.year ?? null
  for (const group of groups.value) {
    const element = document.getElementById(yearAnchor(group.year))
    if (!element) continue
    if (element.getBoundingClientRect().top <= ACTIVE_LINE) current = group.year
    else break
  }
  if (current !== null) activeYear.value = current
}

function onScroll(): void {
  if (rafId) return
  rafId = window.requestAnimationFrame(() => {
    rafId = 0
    pickActive()
  })
}

/**
 * 滚到某一年。
 *
 * **刻意不改 URL**：改了就要 `router.replace`，而 `route.params.year` 一变又会触发
 * 下面的 watch 再滚一次（虽然不会死循环，但白跑一趟）。旧链接的兼容靠 `requestedYear`
 * 在加载后定位即可。
 */
function scrollToYear(year: number): void {
  const element = document.getElementById(yearAnchor(year))
  if (!element) return
  activeYear.value = year
  element.scrollIntoView({ behavior: 'smooth', block: 'start' })
}

async function load(): Promise<void> {
  loading.value = true
  try {
    groups.value = await fetchArchiveGrouped()
    activeYear.value = groups.value[0]?.year ?? null
  } catch {
    groups.value = []
  } finally {
    loading.value = false
  }

  // 等 DOM 更新完再算：分组元素此刻才存在
  await nextTick()
  pickActive()
  if (requestedYear.value) scrollToYear(requestedYear.value)
}

onMounted(() => {
  setPageMeta({ title: '归档', description: '按年份浏览全部文章。' })
  window.addEventListener('scroll', onScroll, { passive: true })
  void load()
})

// 旧链接之间跳转（浏览器前进/后退）时跟着滚
watch(requestedYear, (year) => {
  if (year) scrollToYear(year)
})

onBeforeUnmount(() => {
  window.removeEventListener('scroll', onScroll)
  if (rafId) window.cancelAnimationFrame(rafId)
})
</script>

<template>
  <ContentPage>
    <header class="head">
      <h1 class="head__title">归档</h1>
      <p v-if="groups.length" class="head__meta">
        共 {{ totalPosts }} 篇 · 跨越 {{ groups.length }} 年
      </p>
    </header>

    <p v-if="loading" class="hint">加载中…</p>
    <p v-else-if="!groups.length" class="hint">还没有已发布的文章。</p>

    <div v-else class="archive">
      <nav class="archive__nav" aria-label="年份导航">
        <button
          v-for="group in groups"
          :key="group.year"
          class="year"
          :class="{ 'is-active': activeYear === group.year }"
          :aria-current="activeYear === group.year ? 'true' : undefined"
          type="button"
          @click="scrollToYear(group.year)"
        >
          <span class="year__label">{{ group.year }}</span>
          <span class="year__count">{{ group.total }}</span>
        </button>
      </nav>

      <div class="archive__body">
        <section
          v-for="group in groups"
          :id="yearAnchor(group.year)"
          :key="group.year"
          class="group"
        >
          <h2 class="group__title">{{ group.year }}</h2>
          <ul class="list">
            <li v-for="post in group.posts" :key="post.slug" class="item">
              <RouterLink class="item__link" :to="postPath(post.slug)">
                <span class="item__date">{{ formatMonthDay(post.published_at) }}</span>
                <span class="item__title">{{ post.title }}</span>
              </RouterLink>
            </li>
          </ul>
        </section>
      </div>
    </div>
  </ContentPage>
</template>

<style scoped>
.head {
  margin-bottom: 1.5rem;
}

.head__title {
  margin: 0;
  font-size: 1.5rem;
  font-weight: 600;
}

.head__meta {
  margin: 0.35rem 0 0;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
  font-variant-numeric: tabular-nums;
}

.hint {
  color: var(--color-text-muted);
}

/* ---------- 宽屏：左侧年份常驻，右侧全部展开 ---------- */
.archive {
  display: flex;
  gap: 2rem;
  align-items: flex-start;
}

.archive__nav {
  position: sticky;
  /* 让开悬浮导航（0.85rem + 自身高度） */
  top: 5.5rem;
  display: flex;
  flex-direction: column;
  flex-shrink: 0;
  gap: 0.1rem;
  min-width: 6.5rem;
}

.year {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.6rem;
  padding: 0.35rem 0.7rem;
  border: none;
  /* 左侧指示条标出当前年，比整块高亮更克制 */
  border-left: 2px solid transparent;
  border-radius: 0 var(--radius-sm) var(--radius-sm) 0;
  background: transparent;
  font-size: 0.875rem;
  color: var(--color-text-muted);
  text-align: left;
  cursor: pointer;
  transition:
    color 0.2s ease,
    background 0.2s ease,
    border-color 0.2s ease;
}

.year:hover {
  color: var(--color-text);
  background: var(--color-surface-soft);
}

.year.is-active {
  border-left-color: var(--color-accent);
  color: var(--color-accent);
  background: var(--color-accent-soft);
}

.year__count {
  font-size: 0.75rem;
  font-variant-numeric: tabular-nums;
  opacity: 0.7;
}

.archive__body {
  flex: 1;
  min-width: 0;
}

.group {
  /* 锚点跳转时让开悬浮导航 */
  scroll-margin-top: 5.5rem;
}

.group + .group {
  margin-top: 2rem;
}

.group__title {
  margin: 0 0 0.6rem;
  padding-bottom: 0.4rem;
  border-bottom: 1px solid var(--color-border-soft);
  font-size: 1.125rem;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}

.list {
  margin: 0;
  padding: 0;
  list-style: none;
}

.item__link {
  display: flex;
  gap: 1rem;
  padding: 0.45rem 0.75rem;
  border-radius: var(--radius-sm);
  transition: background 0.2s ease;
}

.item__link:hover {
  background: var(--color-surface);
}

.item__date {
  flex-shrink: 0;
  width: 2.75rem;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
  font-variant-numeric: tabular-nums;
}

.item__title {
  font-size: 0.9375rem;
}

/* ---------- 窄屏：年份列退化为顶部横向胶囊条 ---------- */
@media (max-width: 48rem) {
  .archive {
    flex-direction: column;
    gap: 1.25rem;
  }

  .archive__nav {
    top: 0.85rem;
    z-index: 10;
    flex-direction: row;
    width: 100%;
    overflow-x: auto;
    padding: 0.25rem;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-pill);
    background: var(--color-glass-nav);
    box-shadow: var(--shadow-card);
    backdrop-filter: blur(var(--glass-blur)) saturate(var(--glass-saturate));
    -webkit-backdrop-filter: blur(var(--glass-blur)) saturate(var(--glass-saturate));
    scrollbar-width: none;
  }

  .archive__nav::-webkit-scrollbar {
    display: none;
  }

  .year {
    border-left: none;
    border-radius: var(--radius-pill);
    padding: 0.3rem 0.8rem;
    white-space: nowrap;
  }

  .group {
    scroll-margin-top: 4.5rem;
  }
}
</style>
