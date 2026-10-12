<script setup lang="ts">
/**
 * 搜索页（规划书第十二章：`/api/search?q=xxx`，结果按类型分组）。
 *
 * 安全要点：命中片段里的 `<em>` 是**搜索引擎**插入的高亮标记，
 * 而片段原文来自用户内容，**没有被转义**。因此不能直接 `v-html`——
 * 这里用 DOMPurify 只放行 `<em>` 一种标签，其余一律清掉。
 *
 * 本站点只搜文章：题目检索必须带考试 token，属于考生端的行为，
 * 不放在公开搜索页（否则等于把别人的考卷暴露出来）。
 */
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import DOMPurify from 'dompurify'

import { search } from '../../api/search'
import type { SearchHit, SearchResult } from '../../api/types'
import ContentPage from '../../components/ContentPage.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { formatDate } from '../../utils/format'
import { areaPath } from '../../utils/nav'

const route = useRoute()
const router = useRouter()

const keyword = ref('')
const result = ref<SearchResult | null>(null)
const loading = ref(false)
const error = ref<string | null>(null)

const query = computed(() => String(route.query.q ?? '').trim())

const posts = computed<SearchHit[]>(() => {
  const group = result.value?.groups.find((item) => item.type === 'post')
  return group?.items ?? []
})

/** 只放行高亮标签，防止片段原文里的脚本被当作 HTML 执行。 */
function highlight(value: string): string {
  return DOMPurify.sanitize(value, { ALLOWED_TAGS: ['em'], ALLOWED_ATTR: [] })
}

function hitPath(hit: SearchHit): string {
  return areaPath('blog', `/${hit.slug ?? hit.id}`)
}

async function run(): Promise<void> {
  const text = query.value
  if (!text) {
    result.value = null
    return
  }
  loading.value = true
  error.value = null
  try {
    result.value = await search({ q: text, type: 'post', limit: 20 })
  } catch (err) {
    error.value = err instanceof Error ? err.message : '搜索失败'
    result.value = null
  } finally {
    loading.value = false
  }
}

function submit(): void {
  const text = keyword.value.trim()
  if (!text) return
  void router.push({ path: areaPath('blog', '/search'), query: { q: text } })
}

onMounted(() => {
  setPageMeta({ title: '搜索' })
  keyword.value = query.value
  void run()
})

watch(query, (value) => {
  keyword.value = value
  void run()
})
</script>

<template>
  <ContentPage area="blog">
    <div class="head">
      <h1 class="title">搜索</h1>
      <form class="form" @submit.prevent="submit">
        <input
          v-model="keyword"
          class="input"
          type="search"
          maxlength="100"
          placeholder="搜索文章标题与正文…"
        />
        <button class="button button--primary" type="submit">搜索</button>
      </form>
    </div>

    <p v-if="error" class="hint hint--error">{{ error }}</p>
    <p v-else-if="loading" class="hint">搜索中…</p>

    <template v-else-if="result">
      <p class="count">
        关键词「{{ result.query }}」共找到 <strong>{{ result.total }}</strong> 条结果
      </p>

      <p v-if="!posts.length" class="hint">
        没有匹配的文章。试试更短的关键词，或者检查错别字。
      </p>

      <ul v-else class="list">
        <li v-for="hit in posts" :key="hit.id" class="item">
          <RouterLink class="item__title" :to="hitPath(hit)" v-html="highlight(hit.title)" />
          <p v-if="hit.snippet" class="item__snippet" v-html="highlight(hit.snippet)" />
          <p class="item__meta">
            <span v-if="hit.category_name">{{ hit.category_name }}</span>
            <span v-for="tag in hit.tags" :key="tag" class="tag">{{ tag }}</span>
            <span>{{ formatDate(hit.published_at) }}</span>
          </p>
        </li>
      </ul>
    </template>

    <p v-else class="hint">输入关键词开始搜索。</p>
  </ContentPage>
</template>

<style scoped>
.head {
  margin-bottom: 1.5rem;
}

.title {
  margin: 0 0 0.9rem;
  font-size: 1.5rem;
  font-weight: 600;
}

.form {
  display: flex;
  flex-wrap: wrap;
  gap: 0.6rem;
}

.input {
  flex: 1;
  min-width: 12rem;
  padding: 0.5rem 0.75rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: rgba(255, 255, 255, 0.03);
  color: var(--color-text);
  font-size: 0.9375rem;
}

.input:focus {
  outline: none;
  border-color: var(--color-accent);
}

.count {
  margin: 0 0 1rem;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}

.list {
  margin: 0;
  padding: 0;
  list-style: none;
}

.item {
  padding: 1rem 0;
  border-bottom: 1px solid rgba(255, 255, 255, 0.06);
}

.item__title {
  font-size: 1.0625rem;
  font-weight: 500;
}

.item__title:hover {
  color: var(--color-accent);
}

/* 搜索引擎插入的高亮标签 */
.item__title :deep(em),
.item__snippet :deep(em) {
  font-style: normal;
  color: var(--color-accent);
}

.item__snippet {
  margin: 0.4rem 0 0;
  font-size: 0.875rem;
  line-height: 1.75;
  color: var(--color-text-muted);
  word-break: break-word;
}

.item__meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  margin: 0.5rem 0 0;
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.tag {
  padding: 0.05rem 0.45rem;
  border: 1px solid var(--color-border);
  border-radius: 999px;
}

.hint {
  color: var(--color-text-muted);
}

.hint--error {
  color: #f7768e;
}

.button {
  padding: 0.5rem 1.1rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: transparent;
  font-size: 0.875rem;
  cursor: pointer;
}

.button--primary {
  border-color: var(--color-accent);
  color: var(--color-accent);
}
</style>
