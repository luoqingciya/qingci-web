<script setup lang="ts">
/** 博客列表（规划书 8.3：列表页 + 分类 / 标签筛选 + 分页）。 */
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'

import { fetchCategories, fetchPosts, fetchTags } from '../../api/blog'
import type { Category, PostBrief, Tag } from '../../api/types'
import ContentPage from '../../components/ContentPage.vue'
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
const loading = ref(true)
const error = ref<string | null>(null)

const page = computed(() => Number(route.query.page ?? 1) || 1)
const activeCategory = computed(() => String(route.query.category ?? ''))
const activeTag = computed(() => String(route.query.tag ?? ''))
const totalPages = computed(() => Math.max(1, Math.ceil(total.value / PAGE_SIZE)))

function postPath(slug: string): string {
  return areaPath('blog', `/${slug}`)
}

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    const data = await fetchPosts({
      page: page.value,
      page_size: PAGE_SIZE,
      category: activeCategory.value,
      tag: activeTag.value,
    })
    posts.value = data.items
    total.value = data.total
  } catch (err) {
    error.value = err instanceof Error ? err.message : '文章加载失败'
  } finally {
    loading.value = false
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

onMounted(async () => {
  setPageMeta({ title: '博客', description: '长文、笔记与沉淀。' })
  try {
    const [categoryList, tagList] = await Promise.all([
      fetchCategories(),
      fetchTags(),
    ])
    categories.value = categoryList
    tags.value = tagList
  } catch {
    // 分类/标签加载失败不影响正文列表
  }
  await load()
})

watch(() => route.query, load)
</script>

<template>
  <ContentPage>
    <div class="head">
      <h1 class="title">文章</h1>
      <div class="head__links">
        <RouterLink class="link" :to="areaPath('blog', '/search')">搜索</RouterLink>
        <RouterLink class="link" :to="areaPath('blog', '/archive')">归档</RouterLink>
      </div>
    </div>

    <div v-if="categories.length" class="filters">
      <button
        class="chip"
        :class="{ 'is-active': !activeCategory }"
        type="button"
        @click="applyFilter('category', '')"
      >
        全部
      </button>
      <button
        v-for="item in categories"
        :key="item.id"
        class="chip"
        :class="{ 'is-active': activeCategory === item.slug }"
        type="button"
        @click="applyFilter('category', item.slug)"
      >
        {{ item.name }}
      </button>
    </div>

    <div v-if="tags.length" class="filters filters--tags">
      <button
        v-for="item in tags"
        :key="item.id"
        class="chip chip--tag"
        :class="{ 'is-active': activeTag === item.slug }"
        type="button"
        @click="applyFilter('tag', activeTag === item.slug ? '' : item.slug)"
      >
        #{{ item.name }}
      </button>
    </div>

    <p v-if="loading" class="hint">加载中…</p>
    <p v-else-if="error" class="hint hint--error">{{ error }}</p>
    <p v-else-if="!posts.length" class="hint">这里还没有文章。</p>

    <ul v-else class="list">
      <li v-for="post in posts" :key="post.id" class="item">
        <RouterLink class="item__link" :to="postPath(post.slug)">
          <img
            v-if="post.cover"
            class="item__cover"
            :src="post.cover"
            :alt="post.title"
            loading="lazy"
          />
          <div class="item__body">
            <h2 class="item__title">{{ post.title }}</h2>
            <p v-if="post.summary" class="item__summary">{{ post.summary }}</p>
            <p class="item__meta">
              <span>{{ formatDate(post.published_at) }}</span>
              <span v-if="post.category">· {{ post.category.name }}</span>
              <span v-for="tag in post.tags" :key="tag.id">· #{{ tag.name }}</span>
            </p>
          </div>
        </RouterLink>
      </li>
    </ul>

    <nav v-if="totalPages > 1" class="pager">
      <button
        class="pager__button"
        type="button"
        :disabled="page <= 1"
        @click="goToPage(page - 1)"
      >
        上一页
      </button>
      <span class="pager__info">{{ page }} / {{ totalPages }}</span>
      <button
        class="pager__button"
        type="button"
        :disabled="page >= totalPages"
        @click="goToPage(page + 1)"
      >
        下一页
      </button>
    </nav>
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

.head__links {
  display: flex;
  gap: 0.9rem;
}

.title {
  margin: 0 0 1.5rem;
  font-size: 1.5rem;
  font-weight: 600;
}

.head .title {
  margin-bottom: 1.5rem;
}

.link {
  font-size: 0.875rem;
  color: var(--color-text-muted);
}

.link:hover {
  color: var(--color-accent);
}

.filters {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
  margin-bottom: 1.5rem;
}

.filters--tags {
  margin-top: -0.75rem;
}

.chip {
  padding: 0.3rem 0.8rem;
  border: 1px solid var(--color-border);
  border-radius: 999px;
  background: transparent;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
  cursor: pointer;
  transition:
    color 0.2s ease,
    border-color 0.2s ease;
}

.chip:hover {
  color: var(--color-text);
}

.chip.is-active {
  border-color: var(--color-accent);
  color: var(--color-accent);
}

.chip--tag {
  font-size: 0.75rem;
  opacity: 0.85;
}

.hint {
  color: var(--color-text-muted);
}

.hint--error {
  color: #f7768e;
}

.list {
  margin: 0;
  padding: 0;
  list-style: none;
}

.item + .item {
  margin-top: 0.5rem;
}

.item__link {
  display: flex;
  gap: 1rem;
  padding: 1rem;
  border: 1px solid transparent;
  border-radius: 0.5rem;
  transition:
    background 0.2s ease,
    border-color 0.2s ease;
}

.item__link:hover {
  border-color: var(--color-border);
  background: rgba(255, 255, 255, 0.03);
}

.item__cover {
  width: 7rem;
  height: 4.5rem;
  flex-shrink: 0;
  border-radius: 0.375rem;
  object-fit: cover;
}

.item__body {
  min-width: 0;
}

.item__title {
  margin: 0 0 0.4rem;
  font-size: 1.0625rem;
  font-weight: 600;
  color: var(--color-text);
}

.item__summary {
  margin: 0 0 0.5rem;
  font-size: 0.875rem;
  line-height: 1.7;
  color: var(--color-text-muted);
}

.item__meta {
  display: flex;
  flex-wrap: wrap;
  gap: 0.4rem;
  margin: 0;
  font-size: 0.75rem;
  color: rgba(154, 160, 166, 0.8);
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
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: transparent;
  font-size: 0.8125rem;
  cursor: pointer;
}

.pager__button:disabled {
  opacity: 0.4;
  cursor: not-allowed;
}

.pager__info {
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}
</style>
