<script setup lang="ts">
import { CalendarDays, Clock3, Eye } from '@lucide/vue'
/** 博客详情（规划书 8.3：详情页 + SEO meta / Open Graph）。 */
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'

import { ApiError } from '../../api/client'
import { fetchPost } from '../../api/blog'
import type { PostDetail } from '../../api/types'
import ArticleComments from '../../components/ArticleComments.vue'
import ReaderTools from '../../components/ReaderTools.vue'
import ContentPage from '../../components/ContentPage.vue'
import CoverImage from '../../components/CoverImage.vue'
import ImageLightbox from '../../components/ImageLightbox.vue'
import PageState from '../../components/PageState.vue'
import PostToc from '../../components/PostToc.vue'
import {
  markdownToPlainText,
  renderMarkdownWithHeadings,
} from '../../composables/useMarkdown'
import { beginPage, setPageMeta } from '../../composables/usePageMeta'
import { useToast } from '../../composables/useToast'
import { formatDate } from '../../utils/format'
import { areaPath, postPath, postUrl } from '../../utils/nav'

const route = useRoute()
const router = useRouter()

const previous = router.options.history.state.back
const origin = typeof previous === 'string' && previous.startsWith('/') ? router.resolve(previous) : null
const backLabel = origin?.name === 'blog-search' ? '搜索结果'
  : String(origin?.name).startsWith('blog-archive') ? '归档' : '文章列表'
const canReturn = ['blog', 'blog-search', 'blog-archive', 'blog-archive-year'].includes(String(origin?.name))
function returnToList() {
  if (canReturn) router.back()
  else void router.push(areaPath('blog', '/'))
}
const post = ref<PostDetail | null>(null)
const minutes = computed(() => {
  const text = markdownToPlainText(post.value?.content ?? '')
  const units = text.match(/[a-zA-Z0-9]+|[^\s\p{P}]/gu)?.length ?? 0
  return Math.max(1, Math.ceil(units / 300))
})
const loading = ref(true)
const error = ref<string | null>(null)
const lightbox = ref<{ images: string[]; index: number } | null>(null)
/**
 * 错误是否属于「这篇不存在」。
 * 404 时给「重试」没有意义——同一个 slug 再请求一次还是 404。
 * 后端对不存在的文章返回的业务信息里含「不存在」，据此区分。
 */
const notFound = ref(false)

// App 按路径重新挂载，离场动画期间不能把下一个路由的参数用于本文。
const slug = String(route.params.slug ?? '')
// 渲染结果已通过 markdown-it(html:false) 与 DOMPurify 双层消毒，
// 因此这里使用 v-html 是安全的（见 composables/useMarkdown.ts）。
// 用 withHeadings 版本：目录与正文锚点在同一次解析里产生，id 不会对不上。
const rendered = computed(() => renderMarkdownWithHeadings(post.value?.content))
const html = computed(() => rendered.value.html)
const headings = computed(() => rendered.value.headings)

// ---------------- 阅读进度 ----------------

const articleRef = ref<HTMLElement | null>(null)
const progress = ref(0)
const readerStyle = ref<Record<string,string>>({})
const observer = new ResizeObserver(onScroll)
watch(articleRef, el => {
  observer.disconnect()
  if (el) observer.observe(el)
})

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

// ---------------- 代码块：语言标识 + 复制 ----------------
//
// 正文走 `v-html`，无法在模板里给每个代码块挂组件，因此在渲染完成后
// 用 DOM 操作把 `<pre>` 包进 `.code-block` 并追加工具栏。
// 工具栏放在滚动容器**外面**：否则代码横向滚动时按钮会跟着跑掉。
// `html` 变化时 Vue 会整体替换容器内容，包装元素随之回收，不需要手动清理。

const toast = useToast()

async function copyCode(pre: HTMLElement, button: HTMLButtonElement): Promise<void> {
  const text = pre.textContent ?? ''
  try {
    if (!navigator.clipboard) throw new Error('clipboard unavailable')
    await navigator.clipboard.writeText(text)
    toast.success('代码已复制')
    button.textContent = '已复制'
    window.setTimeout(() => {
      button.textContent = '复制'
    }, 1600)
  } catch {
    toast.error('复制失败，请手动选中代码')
  }
}

async function decorateCodeBlocks(): Promise<void> {
  await nextTick()
  const root = articleRef.value
  if (!root) return
  for (const pre of Array.from(root.querySelectorAll<HTMLElement>('.markdown pre'))) {
    // 已经包装过就跳过（重复装饰会产生嵌套工具栏）
    if (pre.parentElement?.classList.contains('code-block')) continue

    const wrapper = document.createElement('div')
    wrapper.className = 'code-block'
    pre.replaceWith(wrapper)
    wrapper.appendChild(pre)

    const bar = document.createElement('div')
    bar.className = 'code-block__bar'

    const label = document.createElement('span')
    label.className = 'code-block__lang'
    label.textContent = pre.getAttribute('data-language') || '代码'

    const button = document.createElement('button')
    button.type = 'button'
    button.className = 'code-block__copy'
    button.textContent = '复制'
    button.setAttribute('aria-label', '复制这段代码')
    button.addEventListener('click', () => {
      void copyCode(pre, button)
    })

    bar.append(label, button)
    // **插到 pre 之前**，不能 appendChild：
    // `.code-block__bar` 的样式是「上圆角 + 无下边框」，`.code-block pre` 是
    // 「下圆角」，两者都假定工具栏在上。追加到末尾会让工具栏出现在代码下方，
    // 圆角方向与边框也全部反向（实测过）。
    wrapper.prepend(bar)
  }
}

onMounted(() => {
  window.addEventListener('scroll', onScroll, { passive: true })
  void load()
})

// 正文变化后重新装饰（首次加载也走这里：html 从空串变为内容）
watch(html, () => {
  void decorateCodeBlocks()
})

onUnmounted(() => {
  loadRequestId++
  observer.disconnect()
  window.removeEventListener('scroll', onScroll)
})

let loadRequestId = 0

async function load(): Promise<void> {
  const reqId = ++loadRequestId
  loading.value = true
  error.value = null
  notFound.value = false
  lightbox.value = null
  beginPage(true)
  try {
    const data = await fetchPost(slug)
    if (reqId !== loadRequestId || route.params.slug !== slug) return
    if (data.slug !== slug) {
      await router.replace({ path: postPath(data.slug), hash: route.hash })
      return
    }
    post.value = data
    setPageMeta({
      title: data.title,
      url: postUrl(data.slug),
      description: data.summary?.trim() || markdownToPlainText(data.content).slice(0, 150),
      image: data.cover,
      type: 'article',
      article: { published: data.published_at, modified: data.updated_at },
    })
  } catch (err) {
    if (reqId !== loadRequestId || route.params.slug !== slug) return
    post.value = null
    error.value = err instanceof Error ? err.message : '文章加载失败'
    notFound.value = (err instanceof ApiError && err.status === 404) || /不存在/.test(error.value)
    beginPage(false)
    setPageMeta({ title: notFound.value ? '文章不存在' : '文章加载失败' })
  } finally {
    if (reqId === loadRequestId) {
      loading.value = false
      // 正文换了一篇，进度归零（高度也变了）
      await nextTick()
      onScroll()
      if (route.params.slug === slug && headings.value.some(h => '#' + h.id === route.hash)) {
        document.getElementById(route.hash.slice(1))?.scrollIntoView({ block: 'start' })
      }
    }
  }
}

/** 错误态的唯一动作：不存在就回列表，其它错误重试。 */
function handleErrorAction(): void {
  if (notFound.value) returnToList()
  else void load()
}

function onMarkdownClick(event: MouseEvent): void {
  const target = event.target
  if (!(target instanceof HTMLImageElement)) return
  event.preventDefault()
  const clickedSrc = target.getAttribute('src') || target.src
  if (!clickedSrc) return
  const root = articleRef.value
  const images = root
    ? Array.from(root.querySelectorAll<HTMLImageElement>('.markdown img'))
        .map((img) => img.getAttribute('src') || img.src)
        .filter(Boolean)
    : [clickedSrc]
  const index = Math.max(0, images.indexOf(clickedSrc))
  lightbox.value = { images: images.length ? images : [clickedSrc], index }
}

function onLightboxNavigate(index: number): void {
  if (lightbox.value) lightbox.value.index = index
}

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

    <PageState v-if="loading" kind="loading" title="正在加载文章" />
    <PageState
      v-else-if="error"
      kind="error"
      :title="notFound ? '文章不存在' : '无法加载这篇文章'"
      :description="notFound ? '这个链接可能已经失效，或者文章已被删除。' : error"
      :action-label="notFound ? '返回' + backLabel : '重试'"
      @action="handleErrorAction"
    />

    <article v-else-if="post" ref="articleRef" class="post">
      <header class="post__header">
        <h1 class="post__title">{{ post.title }}</h1>
        <p class="post__meta">
          <time :datetime="post.published_at ?? ''"><CalendarDays :size="15" aria-hidden="true" />{{ formatDate(post.published_at) }}</time>
          <span><Clock3 :size="15" aria-hidden="true" />约 {{ minutes }} 分钟读完</span>
          <span><Eye :size="15" aria-hidden="true" />阅读 {{ post.views }}</span>
          <RouterLink
            v-if="post.category"
            class="post__tax"
            :to="{ path: areaPath('blog', '/'), query: { category: post.category.slug } }"
          >
            · {{ post.category.name }}
          </RouterLink>
          <RouterLink
            v-for="tag in post.tags"
            :key="tag.id"
            class="post__tax post__tax--tag"
            :to="{ path: areaPath('blog', '/'), query: { tag: tag.slug } }"
          >
            #{{ tag.name }}
          </RouterLink>
        </p>
        <ReaderTools @change="readerStyle = $event" />
      </header>

      <CoverImage
        v-if="post.cover"
        class="post__cover"
        :src="post.cover"
        :alt="post.title"
        sizes="(max-width: 72rem) 100vw, 68rem"
        eager
      />

      <div class="post__body" :class="{ 'post__body--with-toc': headings.length }">
        <div class="markdown" :style="readerStyle" v-html="html" @click="onMarkdownClick" />
        <PostToc v-if="headings.length" class="post__toc" :headings="headings" />
      </div>

      <!-- 相邻文章：与列表顺序一致（prev 在列表上面那篇） -->
      <nav v-if="post.prev || post.next" class="neighbors">
        <RouterLink
          v-if="post.prev"
          class="neighbor"
          :to="postPath(post.prev.slug)"
        >
          <span class="neighbor__label">← 上一篇</span>
          <span class="neighbor__title">{{ post.prev.title }}</span>
        </RouterLink>
        <!-- 没有相邻时留一个空位，让「下一篇」保持靠右 -->
        <span v-else class="neighbor neighbor--empty" aria-hidden="true" />

        <RouterLink
          v-if="post.next"
          class="neighbor neighbor--next"
          :to="postPath(post.next.slug)"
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
            <RouterLink class="related__link" :to="postPath(item.slug)">
              {{ item.title }}
            </RouterLink>
          </li>
        </ul>
      </section>

      <ArticleComments :key="post.id" :post-id="post.id" />

      <button class="post__back link" type="button" @click="returnToList">
        ← 返回{{ backLabel }}
      </button>
    </article>

    <ImageLightbox
      v-if="lightbox"
      :images="lightbox.images"
      :index="lightbox.index"
      @navigate="onLightboxNavigate"
      @close="lightbox = null"
    />
  </ContentPage>
</template>

<style scoped>
.hint {
  color: var(--color-text-muted);
}

.hint--error {
  color: var(--color-danger);
}

/* 封面保留展示宽度；标题、目录、正文和阅读尾部共用阅读轴线。 */
.post > :not(.post__cover) {
  width: 100%;
  max-width: var(--content-read);
  margin-inline: auto;
}

.post__header {
  margin-bottom: 1.5rem;
}

.post__title {
  margin: 0 0 0.85rem;
  /* 详情页标题是整站最大的一档文字：读者点进来就是为了读它。
     改版前 1.75rem 与列表页标题（1.5rem）差距太小，进详情页缺少「进入」感。 */
  font-size: clamp(1.75rem, 3.2vw, 2.25rem);
  font-weight: 600;
  line-height: 1.3;
  letter-spacing: -0.02em;
}

.post__meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.45rem;
  margin: 0;
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}

.post__tax {
  transition: color 0.16s ease;
}

.post__tax:hover {
  color: var(--color-accent);
}

.post__tax--tag {
  padding: 0.05rem 0.4rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-pill);
}

.post__tax--tag:hover {
  border-color: var(--color-accent-border);
}

/* 有目录时默认（窄屏）放文首，宽屏切到右侧吸顶侧栏，阅读长文时可见高亮章节 */
.post__body--with-toc {
  display: flex;
  flex-direction: column;
}

.post__toc {
  order: -1;
}

@media (min-width: 66rem) {
  .post > .post__body--with-toc {
    max-width: calc(var(--content-read) + 15.5rem);
    display: grid;
    grid-template-columns: minmax(0, var(--content-read)) 14rem;
    gap: 1.5rem;
    align-items: start;
  }

  .post__toc {
    order: 0;
    position: sticky;
    top: 5.5rem;
    max-height: calc(100vh - 7rem);
    overflow-y: auto;
    overscroll-behavior: contain;
    scrollbar-gutter: stable;
    margin-bottom: 0;
  }
}

/* 保留宽幅展示；宽高比与圆角由 CoverImage 承担。 */
.post__cover {
  width: 100%;
  margin-bottom: 1.5rem;
}

.post__back {
  display: block;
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
  z-index: var(--z-nav, 30);
  width: 100%;
  height: 2px;
  background: var(--gradient-accent);
  transform-origin: left center;
  transition: transform 0.1s linear;
  pointer-events: none;
}

/* 相邻文章：2 列等宽 Level 2 交互卡片，窄屏自动堆叠 */
.neighbors {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--grid-gutter);
  margin-top: var(--space-10);
  padding-top: var(--space-6);
  border-top: 1px solid var(--color-border-soft);
}

.neighbor {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
  padding: var(--space-4) var(--space-5);
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-md);
  background: var(--color-surface);
  box-shadow: var(--shadow-card);
  transition:
    transform 0.18s ease,
    border-color 0.18s ease,
    box-shadow 0.18s ease,
    background-color 0.18s ease;
}

.neighbor:hover {
  transform: translateY(-2px);
  border-color: var(--color-accent-border);
  background: var(--color-surface-soft);
  box-shadow: var(--shadow-card-hover);
}

/* 占位：没有相邻时也要撑住宽度，免得「下一篇」被挤到左边 */
.neighbor--empty {
  border: none;
  background: none;
  box-shadow: none;
}

.neighbor--empty:hover {
  transform: none;
  box-shadow: none;
}

.neighbor--next {
  text-align: right;
}

.neighbor__label {
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}

.neighbor__title {
  font-size: var(--text-base);
  font-weight: 500;
  line-height: 1.5;
  color: var(--color-text);
}

/* 相关文章：2 列卡片网格 */
.related {
  margin-top: var(--space-8);
}

.related__title {
  margin: 0 0 var(--space-3);
  font-size: var(--text-sm);
  font-weight: 600;
  color: var(--color-text-muted);
}

.related__list {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--space-3);
  margin: 0;
  padding: 0;
  list-style: none;
}

.related__link {
  display: block;
  height: 100%;
  padding: var(--space-3) var(--space-4);
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-md);
  background: var(--color-surface);
  box-shadow: var(--shadow-card);
  font-size: var(--text-base);
  line-height: 1.5;
  transition:
    transform 0.18s ease,
    border-color 0.18s ease,
    box-shadow 0.18s ease,
    background-color 0.18s ease;
}

.related__link:hover {
  transform: translateY(-2px);
  border-color: var(--color-accent-border);
  background: var(--color-surface-soft);
  box-shadow: var(--shadow-card-hover);
}

@media (max-width: 48rem) {
  .neighbors,
  .related__list {
    grid-template-columns: 1fr;
  }

  .neighbor--empty {
    display: none;
  }
}

.post__header { border-bottom:1px solid var(--color-border-soft); padding-bottom:1.25rem; }
.post__meta { gap:.6rem 1rem; font-variant-numeric:tabular-nums; }
.post__meta :is(time,span) { display:inline-flex; align-items:center; gap:.35rem; }
.post__title { text-wrap:balance; overflow-wrap:anywhere; }

.post .markdown {
  font-size:var(--read-size,1rem); font-family:var(--read-family,var(--font-sans)); line-height:var(--read-leading,1.85);
}
.post .markdown :deep(h2) { font-size:1.32em; }
.post .markdown :deep(h3) { font-size:1.14em; }
</style>
