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
import PageState from '../../components/PageState.vue'
import Pagination from '../../components/Pagination.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { formatDate } from '../../utils/format'
import { areaPath } from '../../utils/nav'

const route = useRoute()
const router = useRouter()

/** 搜索页的主语是搜索框本身：进入页面即聚焦，不用先点一下输入框。 */
const searchInput = ref<HTMLInputElement | null>(null)

const keyword = ref('')
const result = ref<SearchResult | null>(null)
const loading = ref(false)
const error = ref<string | null>(null)

/** 单次检索的返回上限（后端 MAX_LIMIT 为 50）。 */
const SEARCH_LIMIT = 20

const query = computed(() => String(route.query.q ?? '').trim())
const page = computed(() => Math.max(1, Number(route.query.page ?? 1) || 1))

/**
 * 请求序号：连续改关键词时旧请求可能后到，直接写入会让**旧结果覆盖新结果**。
 * 每次发起自增，回来时序号不等就丢弃。
 */
let requestId = 0

const postGroup = computed(
  () => result.value?.groups.find((item) => item.type === 'post') ?? null,
)
const posts = computed<SearchHit[]>(() => postGroup.value?.items ?? [])
const postTotal = computed(() => postGroup.value?.total ?? result.value?.total ?? 0)
const totalPages = computed(() => Math.max(1, Math.ceil(postTotal.value / SEARCH_LIMIT)))

/** 只放行高亮标签，防止片段原文里的脚本被当作 HTML 执行。 */
function highlight(value: string): string {
  return DOMPurify.sanitize(value, { ALLOWED_TAGS: ['em'], ALLOWED_ATTR: [] })
}

function hitPath(hit: SearchHit): string {
  return areaPath('blog', `/${hit.slug ?? hit.id}`)
}

async function run(): Promise<void> {
  const text = query.value
  setPageMeta({ title: text ? `搜索：${text}` : '搜索' })
  if (!text) {
    requestId += 1
    result.value = null
    error.value = null
    loading.value = false
    return
  }
  const current = ++requestId
  loading.value = true
  error.value = null
  try {
    const data = await search({
      q: text,
      type: 'post',
      limit: SEARCH_LIMIT,
      offset: (page.value - 1) * SEARCH_LIMIT,
    })
    if (current !== requestId) return
    result.value = data
  } catch (err) {
    if (current !== requestId) return
    error.value = err instanceof Error ? err.message : '搜索失败'
    result.value = null
  } finally {
    if (current === requestId) loading.value = false
  }
}

function submit(): void {
  const text = keyword.value.trim()
  if (text === query.value && page.value === 1) {
    if (loading.value) return
    void run()
    return
  }
  // 清空关键词后按回车也要生效：否则旧结果一直挂在页面上，
  // 用户会以为「清空」没起作用
  void router.push({ path: areaPath('blog', '/search'), query: text ? { q: text } : {} })
}

function clearKeyword(): void {
  keyword.value = ''
  searchInput.value?.focus()
  submit()
}

function goToPage(next: number): void {
  void router.push({
    query: { ...route.query, page: next > 1 ? next : undefined },
  })
}

onMounted(() => {
  setPageMeta({ title: '搜索' })
  keyword.value = query.value
  // SPA 里原生 autofocus 属性只在首次整页加载时生效，路由进入时要手动聚焦
  if (!query.value) searchInput.value?.focus()
  void run()
})

watch([query, page], ([value]) => {
  keyword.value = value
  void run()
})
</script>

<template>
  <ContentPage area="blog" :data-list-ready="!loading">
    <div class="head">
      <h1 class="title">搜索</h1>
      <form class="form" @submit.prevent="submit">
        <input
          ref="searchInput"
          v-model="keyword"
          class="input"
          type="search"
          aria-label="搜索文章标题与正文"
          maxlength="100"
          placeholder="搜索文章标题与正文…"
          @search="!keyword && query && clearKeyword()"
        />
        <button v-if="keyword" class="button button--lg clear" type="button" @click="clearKeyword">
          清除
        </button>
        <button class="button button--lg button--primary" type="submit">搜索</button>
      </form>
    </div>

    <PageState v-if="loading" kind="loading" title="正在搜索文章" />
    <PageState v-else-if="error" kind="error" title="搜索失败" :description="error" action-label="重试" @action="run" />

    <template v-else-if="result">
      <p v-if="result.degraded" class="degraded">
        全文检索服务暂未启用，当前按标题、摘要与正文直接匹配文章，结果可能不全。
      </p>
      <p class="count">
        关键词「{{ result.query }}」，共找到 <strong>{{ postTotal }}</strong> 条结果
      </p>

      <PageState
        v-if="!posts.length"
        kind="empty"
        :title="page > 1 && postTotal > 0 ? '这一页没有结果' : '没有匹配的文章'"
        :description="page > 1 && postTotal > 0 ? '可以回到第一页查看全部命中结果。' : '试试更短的关键词，或者检查错别字。'"
        :action-label="page > 1 && postTotal > 0 ? '回到第 1 页' : '清除关键词'"
        @action="page > 1 && postTotal > 0 ? goToPage(1) : router.push({ query: {} })"
      />

      <template v-else>
        <ul class="list">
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

        <Pagination
          :page="page"
          :total-pages="totalPages"
          :info="`共 ${postTotal} 条`"
          @change="goToPage"
        />
      </template>
    </template>

    <p v-else class="hint">输入关键词开始搜索。</p>
  </ContentPage>
</template>

<style scoped>
/* 搜索页的主语是「搜索框」，不是标题。
   全局 `.head` 是 `display: flex; justify-content: space-between`，直接把
   标题与表单排成一行，搜索框被挤到右上角只有 150px 宽——这是 scoped 覆盖
   `display` 的原因，不只是补间距。 */
.head {
  display: block;
  margin-bottom: 1.75rem;
}

.title {
  margin: 0 0 1rem;
  font-size: var(--text-2xl);
  font-weight: 600;
  line-height: 1.25;
  letter-spacing: -0.02em;
}

.form {
  display: flex;
  flex-wrap: wrap;
  gap: 0.6rem;
  max-width: 44rem;
}

.input {
  flex: 1;
  min-width: 0;
  padding: 0.65rem 0.9rem;
  font-size: 1rem;
}

/* 降级提示：不要做成红色告警——搜索仍然可用，只是覆盖面变小 */
.degraded {
  margin: 0 0 0.75rem;
  padding: 0.5rem 0.75rem;
  border-left: 2px solid var(--color-warn, #d9a441);
  background: var(--color-surface-alt, rgba(217, 164, 65, 0.08));
  border-radius: var(--radius-sm, 4px);
  font-size: var(--text-sm);
  color: var(--color-text-muted);
}

.count {
  margin: 0 0 1rem;
  font-size: var(--text-sm);
  color: var(--color-text-muted);
}

.list {
  margin: 0;
  padding: 0;
  list-style: none;
}

.item {
  padding: 1.1rem 0;
  border-bottom: 1px solid var(--color-border-soft);
}

.item:last-child {
  border-bottom: none;
}

.item__title {
  font-size: 1.125rem;
  font-weight: 600;
  line-height: 1.4;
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
  margin: 0.45rem 0 0;
  font-size: var(--text-base);
  line-height: 1.75;
  color: var(--color-text-muted);
  word-break: break-word;
}

.item__meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  margin: 0.55rem 0 0;
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}

.tag {
  padding: 0.05rem 0.45rem;
}

.hint {
  color: var(--color-text-muted);
}

.hint--error {
  color: var(--color-danger);
}

/* 手机端使用 search 输入框自带的清空按钮，输入时保持宽度不变。 */
@media (max-width: 34rem) {
  .clear { display: none; }
  .form .button--primary { padding-inline: var(--space-3); }
}
</style>
