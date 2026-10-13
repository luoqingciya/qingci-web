<script setup lang="ts">
/** 博客详情（规划书 8.3：详情页 + SEO meta / Open Graph）。 */
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'

import { fetchPost } from '../../api/blog'
import type { PostDetail } from '../../api/types'
import ContentPage from '../../components/ContentPage.vue'
import { markdownToPlainText, renderMarkdown } from '../../composables/useMarkdown'
import { resetPageMeta, setPageMeta } from '../../composables/usePageMeta'
import { formatDate } from '../../utils/format'
import { areaPath } from '../../utils/nav'

const route = useRoute()

const post = ref<PostDetail | null>(null)
const loading = ref(true)
const error = ref<string | null>(null)

const slug = computed(() => String(route.params.slug ?? ''))
// 渲染结果已通过 markdown-it(html:false) 与 DOMPurify 双层消毒，
// 因此这里使用 v-html 是安全的（见 composables/useMarkdown.ts）。
const html = computed(() => renderMarkdown(post.value?.content))

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  resetPageMeta()
  try {
    const data = await fetchPost(slug.value)
    post.value = data
    setPageMeta({
      title: data.title,
      description: data.summary ?? markdownToPlainText(data.content).slice(0, 150),
      image: data.cover,
      url: window.location.href,
      type: 'article',
    })
  } catch (err) {
    post.value = null
    error.value = err instanceof Error ? err.message : '文章加载失败'
    setPageMeta({ title: '文章不存在' })
  } finally {
    loading.value = false
  }
}

onMounted(load)
watch(slug, load)
</script>

<template>
  <ContentPage>
    <p v-if="loading" class="hint">加载中…</p>
    <p v-else-if="error" class="hint hint--error">{{ error }}</p>

    <article v-else-if="post" class="post">
      <header class="post__header">
        <h1 class="post__title">{{ post.title }}</h1>
        <p class="post__meta">
          <span>{{ formatDate(post.published_at) }}</span>
          <span v-if="post.category">· {{ post.category.name }}</span>
          <span v-for="tag in post.tags" :key="tag.id">· #{{ tag.name }}</span>
        </p>
      </header>

      <img
        v-if="post.cover"
        class="post__cover"
        :src="post.cover"
        :alt="post.title"
      />

      <div class="markdown" v-html="html" />

      <RouterLink class="post__back" :to="areaPath('blog')">
        ← 返回文章列表
      </RouterLink>
    </article>
  </ContentPage>
</template>

<style scoped>
.hint {
  color: var(--color-text-muted);
}

.hint--error {
  color: var(--color-danger);
}

.post__header {
  margin-bottom: 1.5rem;
}

.post__title {
  margin: 0 0 0.75rem;
  font-size: 1.75rem;
  font-weight: 600;
  line-height: 1.35;
}

.post__meta {
  display: flex;
  flex-wrap: wrap;
  gap: 0.4rem;
  margin: 0;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}

.post__cover {
  width: 100%;
  border-radius: var(--radius);
  margin-bottom: 1.5rem;
}

.post__back {
  display: inline-block;
  margin-top: 3rem;
  font-size: 0.875rem;
  color: var(--color-accent);
}

.post__back:hover {
  text-decoration: underline;
  text-underline-offset: 3px;
}
</style>
