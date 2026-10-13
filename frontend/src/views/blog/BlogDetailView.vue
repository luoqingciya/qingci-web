<script setup lang="ts">
/** 博客详情（规划书 8.3：详情页 + SEO meta / Open Graph）。 */
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'

import { fetchPost } from '../../api/blog'
import type { PostDetail } from '../../api/types'
import ContentPage from '../../components/ContentPage.vue'
import PostToc from '../../components/PostToc.vue'
import {
  markdownToPlainText,
  renderMarkdownWithHeadings,
} from '../../composables/useMarkdown'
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
// 用 withHeadings 版本：目录与正文锚点在同一次解析里产生，id 不会对不上。
const rendered = computed(() => renderMarkdownWithHeadings(post.value?.content))
const html = computed(() => rendered.value.html)
const headings = computed(() => rendered.value.headings)

// ---------------- 阅读进度 ----------------

const articleRef = ref<HTMLElement | null>(null)
const progress = ref(0)

function onScroll(): void {
  const article = articleRef.value
  if (!article) return
  const rect = article.getBoundingClientRect()
  // 可滚动的总距离 = 文章高度 − 视口高度；不足一屏时不显示进度
  const scrollable = rect.height - window.innerHeight
  if (scrollable <= 0) {
    progress.value = 0
    return
  }
  progress.value = Math.min(1, Math.max(0, -rect.top / scrollable))
}

onMounted(() => {
  window.addEventListener('scroll', onScroll, { passive: true })
  void load()
})

onUnmounted(() => {
  window.removeEventListener('scroll', onScroll)
})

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
    // 正文换了一篇，进度归零（高度也变了）
    void Promise.resolve().then(onScroll)
  }
}

watch(slug, load)
</script>

<template>
  <ContentPage>
    <!-- 阅读进度：全宽细条贴在视口顶端，不占布局 -->
    <div
      v-if="!loading && !error && post"
      class="progress"
      :style="{ transform: `scaleX(${progress})` }"
      aria-hidden="true"
    />

    <p v-if="loading" class="hint">加载中…</p>
    <p v-else-if="error" class="hint hint--error">{{ error }}</p>

    <article v-else-if="post" ref="articleRef" class="post">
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

      <PostToc :headings="headings" />

      <div class="markdown" v-html="html" />

      <!-- 相邻文章：与列表顺序一致（prev 在列表上面那篇） -->
      <nav v-if="post.prev || post.next" class="neighbors">
        <RouterLink
          v-if="post.prev"
          class="neighbor"
          :to="areaPath('blog', `/${post.prev.slug}`)"
        >
          <span class="neighbor__label">← 上一篇</span>
          <span class="neighbor__title">{{ post.prev.title }}</span>
        </RouterLink>
        <!-- 没有相邻时留一个空位，让「下一篇」保持靠右 -->
        <span v-else class="neighbor neighbor--empty" aria-hidden="true" />

        <RouterLink
          v-if="post.next"
          class="neighbor neighbor--next"
          :to="areaPath('blog', `/${post.next.slug}`)"
        >
          <span class="neighbor__label">下一篇 →</span>
          <span class="neighbor__title">{{ post.next.title }}</span>
        </RouterLink>
      </nav>

      <!-- 相关文章：按共同标签推荐，没有共同标签时整块不出现 -->
      <section v-if="post.related.length" class="related">
        <h2 class="related__title">相关文章</h2>
        <ul class="related__list">
          <li v-for="item in post.related" :key="item.slug">
            <RouterLink class="related__link" :to="areaPath('blog', `/${item.slug}`)">
              {{ item.title }}
            </RouterLink>
          </li>
        </ul>
      </section>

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

/* 阅读进度条：贴在视口顶端、不占布局。
   用 transform: scaleX 而不是 width——transform 只走合成层，滚动时不会触发重排 */
.progress {
  position: fixed;
  top: 0;
  left: 0;
  z-index: 40;
  width: 100%;
  height: 2px;
  background: var(--gradient-accent);
  transform-origin: left center;
  transition: transform 0.1s linear;
  pointer-events: none;
}

/* 相邻文章：左右各一个，窄屏自动堆叠 */
.neighbors {
  display: flex;
  flex-wrap: wrap;
  gap: 0.75rem;
  margin-top: 2.5rem;
  padding-top: 1.5rem;
  border-top: 1px solid var(--color-border-soft);
}

.neighbor {
  display: flex;
  flex: 1;
  min-width: 12rem;
  flex-direction: column;
  gap: 0.25rem;
  padding: 0.75rem 1rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-sm);
  background: var(--color-surface-soft);
  transition:
    border-color 0.2s ease,
    background 0.2s ease;
}

.neighbor:hover {
  border-color: var(--color-accent-border);
  background: var(--color-surface);
}

/* 占位：没有相邻时也要撑住宽度，免得「下一篇」被挤到左边 */
.neighbor--empty {
  border: none;
  background: none;
}

.neighbor--next {
  text-align: right;
}

.neighbor__label {
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.neighbor__title {
  font-size: 0.9375rem;
  line-height: 1.5;
  color: var(--color-text);
}

/* 相关文章 */
.related {
  margin-top: 2rem;
}

.related__title {
  margin: 0 0 0.75rem;
  font-size: 0.9375rem;
  font-weight: 600;
  color: var(--color-text-muted);
}

.related__list {
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
  margin: 0;
  padding: 0;
  list-style: none;
}

.related__link {
  display: block;
  padding: 0.5rem 0.75rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-sm);
  background: var(--color-surface-soft);
  font-size: 0.9375rem;
  line-height: 1.5;
  transition:
    border-color 0.2s ease,
    background 0.2s ease;
}

.related__link:hover {
  border-color: var(--color-accent-border);
  background: var(--color-surface);
}
</style>
