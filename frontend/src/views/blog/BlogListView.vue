<script setup lang="ts">
import { ArrowUpRight, BookOpen, CalendarDays, ChevronDown, LayoutGrid, Rows3, X } from '@lucide/vue'
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'

import { fetchCategories, fetchPosts, fetchTags } from '../../api/blog'
import type { Category, PostBrief, Tag } from '../../api/types'
import ContentPage from '../../components/ContentPage.vue'
import Pagination from '../../components/Pagination.vue'
import CoverImage from '../../components/CoverImage.vue'
import PageState from '../../components/PageState.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { formatDate } from '../../utils/format'
import { postPath } from '../../utils/nav'

const PAGE_SIZE = 10
const VIEW_KEY = 'qingci:blog-layout'
const views = [
  { mode: 'grid', label: '卡片视图', icon: LayoutGrid },
  { mode: 'list', label: '列表视图', icon: Rows3 },
] as const
type View = (typeof views)[number]['mode']

const layout = ref<View>('grid')
try {
  if (localStorage.getItem(VIEW_KEY) === 'list') layout.value = 'list'
} catch { /* 浏览器禁止存储时使用默认视图 */ }

function switchView(mode: View) {
  if (mode === layout.value) return
  layout.value = mode
  try {
    localStorage.setItem(VIEW_KEY, mode)
  } catch { /* 仍可在当前页切换 */ }
}

const route = useRoute()
const router = useRouter()
const page = computed(() => {
  const value = Number(route.query.page)
  return Number.isSafeInteger(value) && value > 0 ? value : 1
})
const activeCategory = computed(() => String(route.query.category ?? ''))
const activeTag = computed(() => String(route.query.tag ?? ''))

const posts = shallowRef<PostBrief[]>([])
// 混排实拍封面和缺省插画时统一比例，让同一行的标题保持对齐。
const coverRatio = computed(() => {
  if (layout.value === 'list') return '4 / 3'
  return posts.value.some(post => post.cover) ? '16 / 9' : '3 / 1'
})
const total = ref(0)
const categories = shallowRef<Category[]>()
const tags = shallowRef<Tag[]>()
const filtersReady = ref(false)
async function loadFilters() {
  filtersReady.value = false
  // 分开保留已成功的筛选项，重试时只补缺失的部分。
  await Promise.allSettled([
    categories.value ?? fetchCategories().then(items => { categories.value = items }),
    tags.value ?? fetchTags().then(items => { tags.value = items }),
  ])
  filtersReady.value = true
}

const tagList = ref<HTMLElement>()
const expanded = ref(false)
const rowLimit = ref(Infinity)
const pinnedTag = ref('')
const orderedTags = computed(() => {
  const items = tags.value ?? []
  if (!pinnedTag.value || expanded.value || pinnedTag.value !== activeTag.value) return items
  const selected = items.find(tag => tag.slug === pinnedTag.value)
  return selected ? [selected, ...items.filter(tag => tag !== selected)] : items
})

// 按实际行高折叠，保留隐藏标签的布局以便窗口变宽时重新测量。
function measureTags() {
  if (!tagList.value) return
  const buttons = Array.from(tagList.value.querySelectorAll('button'))
  const rows = new Set<number>()
  const overflow = buttons.findIndex(button => rows.add(button.offsetTop).size > 2)
  rowLimit.value = overflow < 0 ? Infinity : overflow
  // 只有选中项会被折叠时才置顶，点选可见标签不会让其他按钮挪位。
  if (!expanded.value && overflow >= 0 && orderedTags.value.findIndex(t => t.slug === activeTag.value) >= overflow) {
    pinnedTag.value = activeTag.value
  }
}
const observer = new ResizeObserver(measureTags)
watch(tagList, el => {
  observer.disconnect()
  if (el) observer.observe(el)
}, { flush: 'post' })
watch([orderedTags, activeTag, expanded, filtersReady], measureTags, { flush: 'post' })
const loading = ref(true)
const error = ref<string | null>(null)

const totalPages = computed(() => Math.max(1, Math.ceil(total.value / PAGE_SIZE)))
let currentRequest: AbortController | undefined

async function load(): Promise<void> {
  currentRequest?.abort()
  currentRequest = new AbortController()
  const { signal } = currentRequest
  loading.value = true
  error.value = null
  try {
    const data = await fetchPosts({
      page: page.value,
      page_size: PAGE_SIZE,
      category: activeCategory.value,
      tag: activeTag.value,
    }, signal)
    if (signal.aborted) return
    posts.value = data.items
    total.value = data.total
  } catch (err) {
    if (signal.aborted) return
    posts.value = []
    total.value = 0
    error.value = err instanceof Error ? err.message : '文章加载失败'
  } finally {
    if (!signal.aborted) loading.value = false
  }
}

function applyFilter(key: 'category' | 'tag', value: string): void {
  void router.push({
    query: { ...route.query, [key]: value || undefined, page: undefined },
  })
}

function goToPage(next: number): void {
  void router.push({ query: { ...route.query, page: next } })
}

onMounted(() => {
  setPageMeta({ list: 'blog', title: '博客', description: '长文、笔记与沉淀。' })
  void loadFilters()
  void load()
})

watch([page, activeCategory, activeTag], () => {
  if (route.name === 'blog') void load()
})
onBeforeUnmount(() => {
  observer.disconnect()
  currentRequest?.abort()
})
</script>

<template>
  <ContentPage class="blog-list" :data-list-ready="!loading && filtersReady">
    <div class="head">
      <h1 class="title">文章</h1>
      <span class="post-count" role="status">
        <template v-if="loading && posts.length">更新中…</template>
        <template v-else-if="total">{{ total }} 篇</template>
      </span>
      <button v-if="activeCategory || activeTag" class="link clear" type="button" aria-label="清除筛选"
        title="清除筛选" @click="router.push({ query: {} })">
        <X :size="16" aria-hidden="true" /><span>清除筛选</span>
      </button>
      <div class="view-switch" role="group" aria-label="文章视图">
        <button v-for="view in views" :key="view.mode" type="button"
          :title="view.label" :aria-label="view.label" :aria-pressed="view.mode === layout"
          @click="switchView(view.mode)">
          <component :is="view.icon" :size="18" aria-hidden="true" />
        </button>
      </div>
    </div>

    <div v-if="!filtersReady" class="filters filter-placeholder" aria-hidden="true">
      <span v-for="n in 3" :key="n"></span>
    </div>
    <div v-if="filtersReady && categories?.length" class="filters" role="group" aria-label="按分类筛选">
      <button
        class="chip"
        :class="{ 'is-active': !activeCategory }"
        type="button"
        :aria-pressed="!activeCategory"
        @click="applyFilter('category', '')"
      >
        全部分类
      </button>
      <button
        v-for="item in categories"
        :key="item.id"
        :title="item.name"
        class="chip"
        :class="{ 'is-active': activeCategory === item.slug }"
        type="button"
        :aria-pressed="activeCategory === item.slug"
        @click="applyFilter('category', item.slug)"
      >
        {{ item.name }}
      </button>
    </div>

    <div v-if="filtersReady && tags?.length" id="blog-tags" ref="tagList" class="filters filters--tags"
      role="group" aria-label="按标签筛选" :class="{ collapsed: !expanded }">
      <button
        v-for="(item, i) in orderedTags"
        :style="{ visibility: !expanded && i >= rowLimit ? 'hidden' : undefined }"
        :aria-pressed="activeTag === item.slug"
        :key="item.id"
        :title="item.name"
        class="chip chip--tag"
        :class="{ 'is-active': activeTag === item.slug }"
        type="button"
        @click="applyFilter('tag', activeTag === item.slug ? '' : item.slug)"
      >
        #{{ item.name }}
      </button>
    </div>
    <div v-if="orderedTags.length > rowLimit" class="filter-actions">
      <button type="button" class="link toggle" aria-controls="blog-tags"
        :aria-expanded="expanded" @click="expanded = !expanded">
        {{ expanded ? '收起标签' : '全部标签 (' + orderedTags.length + ')' }}
        <ChevronDown :size="16" aria-hidden="true" />
      </button>
    </div>
    <div v-if="filtersReady && (!categories || !tags)" class="filter-error" role="status">
      {{ !categories && !tags ? '分类和标签' : !categories ? '分类' : '标签' }}加载失败
      <button type="button" class="link" @click="loadFilters">重试</button>
    </div>

    <PageState v-if="(loading && !posts.length) || !filtersReady" kind="loading" title="正在加载文章" list />
    <PageState v-else-if="error" kind="error" title="文章加载失败" :description="error" action-label="重试" @action="load" />
    <PageState v-else-if="!posts.length" kind="empty" :icon="BookOpen"
      :title="
        activeCategory || activeTag
          ? '没有符合筛选条件的文章'
          : page > 1
            ? '这一页没有文章'
            : '这里还没有文章'
      "
      :description="
        activeCategory || activeTag
          ? '可以清除分类和标签，浏览全部文章。'
          : page > 1
            ? '可以回到第 1 页查看全部文章。'
            : '新的文章发布后会显示在这里。'
      "
      :action-label="activeCategory || activeTag ? '清除筛选' : page > 1 ? '回到第 1 页' : ''"
      @action="activeCategory || activeTag ? router.push({ query: {} }) : goToPage(1)"
    />

    <template v-else>
      <ul class="list" :class="{ 'list--compact': layout === 'list' }" :aria-busy="loading" :inert="loading">
        <li v-for="(post,i) in posts" :key="post.id" class="item" :style="{ '--row': Math.min(i, 2) }">
          <RouterLink class="item__link" :to="postPath(post.slug)" :aria-labelledby="'post-' + post.id">
            <CoverImage
              v-if="layout === 'grid' || post.cover"
              aria-hidden="true"
              :eager="i === 0 && !!post.cover"
              :ratio="coverRatio"
              class="item__cover"
              :src="post.cover"
              :alt="post.title"
              :sizes="layout === 'list' ? '136px' : '(max-width: 48rem) 100vw, (min-width: 80rem) 560px, 44vw'"
            />
            <div class="item__body">
              <h2 class="item__title" :id="'post-' + post.id">{{ post.title }}<ArrowUpRight :size="18" aria-hidden="true" /></h2>
              <p v-if="post.summary" class="item__summary">{{ post.summary }}</p>
              <p class="item__meta">
                <time :datetime="post.published_at ?? ''"><CalendarDays :size="14" aria-hidden="true" /> {{ formatDate(post.published_at) }}</time>
                <span v-if="post.category">{{ post.category.name }}</span>
                <span v-for="tag in post.tags.slice(0, 2)" :key="tag.id">#{{ tag.name }}</span>
                <span v-if="post.tags.length > 2" :title="post.tags.slice(2).map(tag => tag.name).join('、')">
                  +{{ post.tags.length - 2 }}
                </span>
              </p>
            </div>
          </RouterLink>
        </li>
      </ul>

      <Pagination
        :page="page"
        :total-pages="totalPages"
        @change="goToPage"
      />
    </template>
  </ContentPage>
</template>

<style scoped>
.filter-placeholder span {
  height: 2.75rem;
  width: 4.5rem;
  border-radius: 2rem;
  background: var(--color-surface-elevated);
}
.head {
  gap: var(--space-3);
}

.head .title {
  font-weight: 600;
}

.post-count {
  min-width: 0;
  flex: 1;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
  color: var(--color-text-muted);
  font-size: var(--text-sm);
  font-variant-numeric: tabular-nums;
}

.clear {
  padding-inline: .25rem;
}

.view-switch {
  display: inline-flex;
  gap: 2px;
  padding: 3px;
  background: var(--color-surface);
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-md);
}

.view-switch button {
  display: grid;
  place-items: center;
  width: 2.65rem;
  height: 2.2rem;
  background: transparent;
  border: 1px solid transparent;
  border-radius: calc(var(--radius-md) - 4px);
  color: var(--color-text-muted);
  cursor: pointer;
  transition: color .16s, border-color .16s, background-color .16s;
}

.view-switch button:hover {
  color: var(--color-text);
}

.view-switch button[aria-pressed="true"] {
  border-color: var(--color-accent-border);
  background: var(--color-accent-soft);
  color: var(--color-accent);
}

.filters,
.filter-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0 var(--space-5);
  margin-bottom: var(--space-5);
}

.filters {
  border-bottom: 1px solid var(--color-border-soft);
}

.chip {
  display: block;
  padding: .55rem 0;
  border: none;
  border-bottom: 2px solid transparent;
  border-radius: 0;
  background: transparent;
  font-size: var(--text-sm);
  color: var(--color-text-muted);
  max-width: 100%;
  text-overflow: ellipsis;
  white-space: nowrap;
  overflow: hidden;
}

.chip:hover {
  color: var(--color-text);
  background: transparent;
}

.chip.is-active {
  border-bottom-color: var(--color-accent);
  background: transparent;
  color: var(--color-accent);
}

.filters--tags {
  --tag-height: 2rem;
  position: relative;
  gap: .5rem;
  border-bottom: none;
}

.filters--tags.collapsed {
  max-height: calc(2 * var(--tag-height) + .5rem);
  overflow: clip;
  overflow-clip-margin: 5px;
}

.filters--tags .chip {
  height: var(--tag-height);
  padding: .15rem .7rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-pill);
  font-size: var(--text-xs);
}

.filters--tags .chip:hover {
  border-color: var(--color-border-strong);
}

.filters--tags .chip.is-active {
  border-color: var(--color-accent-border);
  background: var(--color-accent-soft);
}

.filter-actions {
  margin-top: calc(-1 * var(--space-3));
}

.filter-actions .link {
  min-height: 2.3rem;
  padding-inline: 0;
}

.toggle[aria-expanded="true"] svg {
  transform: rotate(180deg);
}

.filter-error {
  margin-bottom: var(--space-4);
  font-size: var(--text-sm);
  color: var(--color-text-muted);
}

.list {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--grid-gutter);
  margin: 0;
  padding: 0;
  list-style: none;
}

/* 快速响应不闪烁，慢请求保留旧内容的尺寸，暂时禁止打开旧结果。 */
.list[inert] {
  opacity: .55;
  transition: opacity .18s ease .16s;
}

.item {
  display: flex;
}

.item__link {
  display: flex;
  flex-direction: column;
  gap: var(--space-4);
  width: 100%;
  min-width: 0;
  padding: var(--space-5);
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-md);
  background: var(--color-surface);
  box-shadow: var(--shadow-card);
  transition: transform .18s var(--ease-out), border-color .18s, background-color .18s;
}

.item__link:is(:hover, :focus-visible) {
  border-color: var(--color-accent-border);
  background: var(--color-surface-soft);
}

.item__cover {
  flex: none;
  width: 100%;
  border-radius: var(--radius-sm);
}

.item__body {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-width: 0;
  gap: var(--space-2);
}

.item__title {
  display: flex;
  justify-content: space-between;
  gap: var(--space-4);
  margin: 0;
  font-size: 1.125rem;
  font-weight: 600;
  line-height: 1.45;
  color: var(--color-text);
  transition: color .16s;
}

.item__title svg {
  flex: none;
  margin-top: .2rem;
  color: var(--color-accent);
}

.item__link:is(:hover, :focus-visible) .item__title {
  color: var(--color-accent);
}

.item__summary {
  display: -webkit-box;
  -webkit-line-clamp: 3;
  -webkit-box-orient: vertical;
  line-clamp: 3;
  overflow: hidden;
  margin: 0;
  font-size: var(--text-base);
  line-height: 1.75;
  color: var(--color-text-secondary);
}

.item__meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: .25rem .8rem;
  margin: auto 0 0;
  padding-top: var(--space-2);
  font-size: var(--text-xs);
  color: var(--color-text-muted);
  font-variant-numeric: tabular-nums;
}

.item__meta time {
  display: inline-flex;
  align-items: center;
  gap: .4rem;
}

.item__meta span {
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.list--compact {
  grid-template-columns: minmax(0, 1fr);
  gap: 0;
}

.list--compact .item__link {
  flex-direction: row;
  align-items: center;
  padding: var(--space-5) 0;
  border-width: 1px 0 0;
  border-radius: 0;
  background: transparent;
  box-shadow: none;
}

.list--compact .item__cover {
  width: 8rem;
}

.list--compact .item__summary {
  -webkit-line-clamp: 1;
  line-clamp: 1;
  font-size: var(--text-sm);
}

.list--compact .item__meta {
  padding-top: 0;
}

@media (min-width: 56rem) {
  /* 奇数张卡片时，首篇横向占满两列。 */
  .list:not(.list--compact) .item:first-child:nth-last-child(odd) {
    grid-column: 1 / -1;
  }

  .list:not(.list--compact) .item:first-child:nth-last-child(odd) .item__link {
    flex-direction: row;
    align-items: center;
    gap: var(--space-6);
    padding: var(--space-6);
    border-radius: var(--radius-lg);
  }

  .list:not(.list--compact) .item:first-child:nth-last-child(odd) .item__cover {
    width: 44%;
    max-width: 26rem;
  }

  .list:not(.list--compact) .item:first-child:nth-last-child(odd) .item__title {
    font-size: var(--text-xl);
  }
}

@media (max-width: 48rem), (pointer: coarse) {
  .view-switch button, .chip, .link { min-height: 2.75rem; }
  .filters--tags { --tag-height: 2.75rem; }
}

@media (max-width: 48rem) {
  .head {
    gap: var(--space-2);
    margin-bottom: var(--space-4);
  }
  .list { grid-template-columns: minmax(0, 1fr); }
  .item__link { padding: var(--space-4); }
  .list--compact .item__link { gap: var(--space-3); }
  .list--compact .item__title { font-size: var(--text-base); gap: var(--space-2); }
  .list--compact .item__cover { width: 23%; }
}

@media (max-width: 23rem) {
  .clear { min-width: 2.75rem; }
  .clear span { display: none; }
  .item__meta { column-gap: .45rem; }
}

@media (prefers-reduced-motion: no-preference) and (hover: hover) {
  .list:not(.list--compact) .item__link:hover { transform: translateY(-2px); }
  .item__title svg { transition: transform .2s var(--ease-out); }
  .item__link:is(:hover, :focus-visible) .item__title svg { transform: translate(2px, -2px); }
}
</style>
