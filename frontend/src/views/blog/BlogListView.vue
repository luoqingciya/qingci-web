<script setup lang="ts">
import { BookOpen, ArrowUpRight, CalendarDays } from '@lucide/vue'
/** 博客列表（规划书 8.3：列表页 + 分类 / 标签筛选 + 分页）。 */
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'

import { fetchCategories, fetchPosts, fetchTags } from '../../api/blog'
import type { Category, PostBrief, Tag } from '../../api/types'
import ContentPage from '../../components/ContentPage.vue'
import Pagination from '../../components/Pagination.vue'
import CoverImage from '../../components/CoverImage.vue'
import PageState from '../../components/PageState.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { formatDate } from '../../utils/format'
import { areaPath } from '../../utils/nav'

const PAGE_SIZE = 10

const route = useRoute()
const router = useRouter()

const posts = ref<PostBrief[]>([])
const total = ref(0)
const categories = ref<Category[]>([])
const tags = ref<Tag[]>([])
const filtersReady = ref(false)
const tagList = ref<HTMLElement>()
const expanded = ref(false)
const rowLimit = ref(Infinity)
const orderedTags = computed(() => {
  const selected = tags.value.find(tag => tag.slug === activeTag.value)
  return selected ? [selected, ...tags.value.filter(tag => tag !== selected)] : tags.value
})

// 按实际行高折叠，保留隐藏标签的布局以便窗口变宽时重新测量。
function measureTags() {
  if (!tagList.value) return
  const buttons = Array.from(tagList.value.querySelectorAll('button'))
  const rows = new Set<number>()
  const overflow = buttons.findIndex(button => rows.add(button.offsetTop).size > 2)
  rowLimit.value = overflow < 0 ? Infinity : overflow
}
const observer = new ResizeObserver(measureTags)
watch(tagList, el => {
  observer.disconnect()
  if (el) observer.observe(el)
}, { flush: 'post' })
watch(orderedTags, measureTags, { flush: 'post' })
onBeforeUnmount(() => observer.disconnect())
const loading = ref(true)
const error = ref<string | null>(null)

const page = computed(() => Math.max(1, Number(route.query.page ?? 1) || 1))
const activeCategory = computed(() => String(route.query.category ?? ''))
const activeTag = computed(() => String(route.query.tag ?? ''))
const totalPages = computed(() => Math.max(1, Math.ceil(total.value / PAGE_SIZE)))
let loadRequestId = 0

function postPath(slug: string): string {
  return areaPath('blog', `/${slug}`)
}

async function load(): Promise<void> {
  const reqId = ++loadRequestId
  loading.value = true
  error.value = null
  try {
    const data = await fetchPosts({
      page: page.value,
      page_size: PAGE_SIZE,
      category: activeCategory.value,
      tag: activeTag.value,
    })
    if (reqId !== loadRequestId) return
    posts.value = data.items
    total.value = data.total
  } catch (err) {
    if (reqId !== loadRequestId) return
    error.value = err instanceof Error ? err.message : '文章加载失败'
  } finally {
    if (reqId === loadRequestId) loading.value = false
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
  setPageMeta({ title: '博客', description: '长文、笔记与沉淀。' })
  void Promise.all([fetchCategories(), fetchTags()])
    .then(([categoryList, tagList]) => {
      categories.value = categoryList
      tags.value = tagList
    })
    .catch(() => {
      // 分类/标签加载失败不影响正文列表
    })
    .finally(() => { filtersReady.value = true })
  void load()
})

watch(() => route.query, load)
</script>

<template>
  <ContentPage :data-list-ready="!loading && filtersReady">
    <div class="head">
      <h1 class="title">文章</h1>
      <span v-if="!loading && total" class="post-count">{{ total }} 篇</span>
      <div class="filter-actions">
        <button v-if="activeCategory || activeTag" class="link" type="button" @click="router.push({ query: {} })">
          清除筛选
        </button>
        <button v-if="tags.length > rowLimit" type="button" class="link toggle" aria-controls="blog-tags"
          :aria-expanded="expanded" @click="expanded = !expanded">
          {{ expanded ? '收起标签 ↑' : '全部标签 (' + tags.length + ') ↓' }}
        </button>
      </div>
    </div>

    <div v-if="categories.length" class="filters">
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
        class="chip"
        :class="{ 'is-active': activeCategory === item.slug }"
        type="button"
        :aria-pressed="activeCategory === item.slug"
        @click="applyFilter('category', item.slug)"
      >
        {{ item.name }}
      </button>
    </div>

    <div v-if="tags.length" class="tag-section">
      <div id="blog-tags" ref="tagList" class="filters filters--tags" :class="{ collapsed: !expanded }">
        <button
          v-for="(item, i) in orderedTags"
          :style="{ visibility: !expanded && i >= rowLimit ? 'hidden' : undefined }"
          :aria-pressed="activeTag === item.slug"
          :key="item.id"
          class="chip chip--tag"
          :class="{ 'is-active': activeTag === item.slug }"
          type="button"
          @click="applyFilter('tag', activeTag === item.slug ? '' : item.slug)"
        >
          #{{ item.name }}
        </button>
      </div>
    </div>

    <PageState v-if="loading" kind="loading" title="正在加载文章" description="列表加载完成后会显示在这里。" />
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
      <ul class="list">
        <li v-for="(post,i) in posts" :key="post.id" class="item" :style="{ '--row': i }">
          <RouterLink class="item__link" :to="postPath(post.slug)">
            <CoverImage
              :eager="i === 0 && !!post.cover"
              :ratio="post.cover ? '16 / 9' : '3 / 1'"
              class="item__cover"
              :src="post.cover"
              :alt="post.title"
              sizes="(max-width: 48rem) 100vw, 44vw"
            />
            <div class="item__body">
              <h2 class="item__title">{{ post.title }}<ArrowUpRight :size="18" aria-hidden="true" /></h2>
              <p v-if="post.summary" class="item__summary">{{ post.summary }}</p>
              <p class="item__meta">
                <time :datetime="post.published_at ?? ''"><CalendarDays :size="14" aria-hidden="true" /> {{ formatDate(post.published_at) }}</time>
                <span v-if="post.category">· {{ post.category.name }}</span>
                <span v-for="tag in post.tags" :key="tag.id">· #{{ tag.name }}</span>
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
.head {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  justify-content: space-between;
  gap: 1rem;
}

/* 列表页是阅读入口，标题按全站统一的页标题尺度（--text-2xl）。
   改版前这里 scoped 覆盖成 1.5rem，比正文只大 1.5 倍，页面没有视觉起点。 */
.title {
  margin: 0 0 1.5rem;
  font-size: var(--text-2xl);
  font-weight: 600;
  line-height: 1.25;
  letter-spacing: -0.02em;
}

.head .title {
  margin: 0;
}

.link {
  font-size: var(--text-sm);
  color: var(--color-text-muted);
}

.link:hover {
  color: var(--color-accent);
}

/* 分类用**下划线标签**，不用胶囊。
   胶囊留给「可多选的标签集合」（下面那排 #tag），两种形态形成区分；
   改版前分类和标签都是胶囊，扫读时分不清哪个是单选、哪个是多选。 */
.filters {
  display: flex;
  flex-wrap: wrap;
  gap: 0 var(--space-4);
  margin-bottom: 1.25rem;
  border-bottom: 1px solid var(--color-border-soft);
}

.filters--tags {
  position: relative;
  gap: 0.5rem;
  margin-top: -0.5rem;
  margin-bottom: 0;
  border-bottom: none;
}

.chip {
  padding: 0.5rem 0;
  border: none;
  border-bottom: 2px solid transparent;
  border-radius: 0;
  background: transparent;
  font-size: var(--text-sm);
  color: var(--color-text-muted);
  transition: color 0.16s ease, border-color 0.16s ease;
}

.chip:hover {
  color: var(--color-text);
  background: transparent;
}

.chip.is-active {
  border-bottom-color: var(--color-accent);
  background: transparent;
  color: var(--color-text);
}

/* 标签是集合型筛选，保留胶囊——它们与分类不是同一类控件 */
.filter-actions { display: flex; flex-wrap: wrap; align-items: center; }
.tag-section { margin-bottom: var(--space-5); }
.filters--tags.collapsed { max-height: 4.5rem; overflow: clip; }
.toggle { min-height: 2.25rem; color: var(--color-accent); }
.filters--tags .chip {
  height: 2rem;
  max-width: 100%;
  text-overflow: ellipsis;
  white-space: nowrap;
  overflow: hidden;
  padding: 0.15rem 0.6rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-pill);
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}

.filters--tags .chip:hover {
  border-color: var(--color-border);
  color: var(--color-text-muted);
}

.filters--tags .chip.is-active {
  border-color: var(--color-accent-border);
  background: var(--color-accent-soft);
  color: var(--color-accent);
}

.hint {
  color: var(--color-text-muted);
}

.hint--error {
  color: var(--color-danger);
}

.list {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--grid-gutter);
  margin: 0;
  padding: 0;
  list-style: none;
}

.item {
  display: flex;
}

/* 2 列栅格卡片：独立 Level 2 承载面 + 同心圆角 + 柔和悬停抬升 */
.item__link {
  display: flex;
  flex-direction: column;
  gap: var(--space-4);
  width: 100%;
  padding: var(--space-5);
  border-radius: var(--radius-md);
  background: var(--color-sheen);
  transition:
    transform 0.18s ease,
    border-color 0.18s ease,
    box-shadow 0.18s ease,
    background-color 0.18s ease;
}

.item__link:hover {
  transform: translateY(-2px);
  background: var(--color-surface-soft);

}

.item__cover {
  width: 100%;
  flex-shrink: 0;
  border-radius: var(--radius-sm);
  overflow: hidden;
}

.item__body {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-width: 0;
}

.item__title {
  margin: 0 0 0.4rem;
  font-size: 1.125rem;
  font-weight: 600;
  line-height: 1.4;
  letter-spacing: -0.01em;
  color: var(--color-text);
  transition: color 0.16s ease;
}

.item__link:hover .item__title {
  color: var(--color-accent);
}

.item__summary {
  display: -webkit-box;
  -webkit-line-clamp: 3;
  -webkit-box-orient: vertical;
  line-clamp: 3;
  overflow: clip;
  margin: 0 0 0.65rem;
  font-size: var(--text-base);
  line-height: 1.75;
  color: var(--color-text-secondary);
}

.item__meta {
  display: flex;
  flex-wrap: wrap;
  gap: 0.45rem;
  margin: auto 0 0;
  padding-top: var(--space-2);
  font-size: var(--text-xs);
  color: var(--color-text-dim);
  font-variant-numeric: tabular-nums;
}

.pager {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 1rem;
  margin-top: 2rem;
}

.pager__button {
  padding: 0.35rem 0.9rem;
  font-size: var(--text-sm);
}

.pager__info {
  font-size: var(--text-sm);
  color: var(--color-text-muted);
  font-variant-numeric: tabular-nums;
}

@media (min-width: 56rem) {
  /* 总数为奇数时首篇跨两列横向展示，偶数时保持整齐双列避免孤卡 */
  .item:first-child:nth-last-child(odd) {
    grid-column: 1 / -1;
  }

  .item:first-child:nth-last-child(odd) .item__link {
    flex-direction: row;
    align-items: stretch;
    gap: var(--space-6);
    padding: var(--space-6);
    border-radius: var(--radius-lg);
  }

  .item:first-child:nth-last-child(odd) .item__cover {
    width: 44%;
    max-width: 26rem;
    align-self: center;
  }

  .item:first-child:nth-last-child(odd) .item__title {
    font-size: var(--text-xl);
  }
}

@media (max-width: 48rem) {
  .head { gap: var(--space-1); margin-bottom: var(--space-3); }
  .list {
    grid-template-columns: 1fr;
  }

  .item__link {
    padding: var(--space-4);
  }
}

.post-count { margin-right:auto; color:var(--color-text-muted); font-size:var(--text-sm); }
.item__title { display:flex; justify-content:space-between; gap:1rem; overflow-wrap:anywhere; }
.item__title svg { flex:none; margin-top:.2rem; color:var(--color-accent); }
.item__link { background:var(--color-surface); border:1px solid var(--color-border-soft); box-shadow:var(--shadow-card); }
.item__link:is(:hover,:focus-visible) { border-color:var(--color-accent-border); }
.item__meta time { display:inline-flex; align-items:center; gap:.4rem; }
@media(prefers-reduced-motion:no-preference) {
  .item__title svg { transition:transform .24s var(--ease-out); }
  .item__link:is(:hover,:focus-visible) svg { transform:translate(2px,-2px); }
}

</style>
