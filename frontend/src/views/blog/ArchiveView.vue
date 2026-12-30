<script setup lang="ts">
import { CalendarDays, ArrowUpRight } from '@lucide/vue'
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
import PageState from '../../components/PageState.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { formatMonthDay } from '../../utils/format'
import { scrollToElement } from '../../utils/scroll'
import { areaUrl, postPath } from '../../utils/nav'

const route = useRoute()

const groups = ref<ArchiveGroup[]>([])
const loading = ref(true)
const error = ref<string | null>(null)
const activeYear = ref<number | null>(null)

const totalPosts = computed(() => groups.value.reduce((sum, group) => sum + group.total, 0))

/** 旧链接 `/archive/2026` 带过来的年份。 */
const requestedYear = computed(() => {
  const raw = route.params.year
  return raw ? Number(raw) : null
})

function yearAnchor(year: number): string {
  return `year-${year}`
}

// ---------------- 滚动高亮 ----------------

/** 判定线与 CSS 锚点偏移一致，避免手机导航折行后跳转高亮退回上一年。 */
function activeLine(): number {
  const firstYear = groups.value[0]?.year
  const element = firstYear === undefined ? null : document.getElementById(yearAnchor(firstYear))
  if (!element) return 120
  return Number.parseFloat(window.getComputedStyle(element).getPropertyValue('scroll-margin-top')) + 2
}

let rafId = 0
let bottomTarget: number | null = null
let wasAtBottom = false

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

  // 多个年份可能都只能滚到页底。保留显式选择，手动离开页底后恢复按位置高亮。
  const atBottom =
    window.scrollY + window.innerHeight >= document.documentElement.scrollHeight - 2
  if (atBottom) {
    wasAtBottom = true
    activeYear.value = bottomTarget ?? groups.value[groups.value.length - 1]?.year ?? activeYear.value
    return
  }
  if (wasAtBottom) {
    bottomTarget = null
    wasAtBottom = false
  }

  const line = activeLine()
  let current = groups.value[0]?.year ?? null
  for (const group of groups.value) {
    const element = document.getElementById(yearAnchor(group.year))
    if (!element) continue
    if (element.getBoundingClientRect().top <= line) current = group.year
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
  const top = element.getBoundingClientRect().top + window.scrollY - (activeLine() - 2)
  const maxScroll = document.documentElement.scrollHeight - window.innerHeight
  bottomTarget = top >= maxScroll - 2 ? year : null
  activeYear.value = year
  scrollToElement(element)
}

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    groups.value = await fetchArchiveGrouped()
    activeYear.value = groups.value[0]?.year ?? null
  } catch (err) {
    error.value = err instanceof Error ? err.message : '归档加载失败'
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
  const year = requestedYear.value
  const byYear = year && Number.isInteger(year) && year >= 1900 && year <= 9999
  const path = byYear ? '/archive/' + year : '/archive'
  setPageMeta({
    title: byYear ? year + ' 年归档' : '归档',
    description: '按年份浏览全部文章。',
    url: new URL(areaUrl('blog', path), location.origin).href,
  })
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
  <ContentPage :data-list-ready="!loading">
    <header class="head">
      <h1 class="head__title">归档</h1>
      <p v-if="groups.length" class="head__meta">
        共 {{ totalPosts }} 篇 · 跨越 {{ groups.length }} 年
      </p>
    </header>

    <PageState v-if="loading" list kind="loading" title="正在加载归档" />
    <PageState v-else-if="error" kind="error" title="归档加载失败" :description="error" action-label="重试" @action="load" />
    <PageState v-else-if="!groups.length" kind="empty" :icon="CalendarDays" title="还没有已发布的文章" description="文章发布后会按年份整理在这里。" />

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
                <ArrowUpRight :size="16" aria-hidden="true" />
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

.item__link svg { color:var(--color-text-dim); flex:none; margin:.27rem 0 0 auto; }
.item__link:is(:hover,:focus-visible) { background:var(--color-hover); color:var(--color-accent); }
@media(prefers-reduced-motion:no-preference) {
  .item__link svg { transition:transform .2s var(--ease-out); }
  .item__link:is(:hover,:focus-visible) svg { transform:translate(2px,-2px); color:var(--color-accent); }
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
  .item__link, .year { min-height:2.75rem; }
  .archive {
    flex-direction: column;
    gap: 1.25rem;
  }

  /* 窄屏仅主导航吸顶，年份条留在内容流，避免两个导航占同一位置。 */
  .archive__nav {
    position: static;
    flex-direction: row;
    /* `fit-content` 而不是 `100%`：只有一两个年份时，满宽容器会在右侧留出
       一大片空白，看起来像一个空的输入框。年份多时仍靠 max-width 触发横向滚动。 */
    width: fit-content;
    max-width: 100%;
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

  .group {
    /* 手机导航可能折成两行，为年份标题预留完整空间。 */
    scroll-margin-top: 8rem;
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

}
</style>
