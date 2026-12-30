<script setup lang="ts">
/**
 * 文章目录。
 *
 * 标题由 `renderMarkdownWithHeadings` 在渲染时收集（见 `composables/useMarkdown.ts`），
 * 所以这里的 `id` 与正文里的锚点天然一致，不需要再解析一次 HTML。
 *
 * 当前章节用 IntersectionObserver 判定：监听所有标题元素，取**最后一个已经进入
 * 视口顶部区域**的——比滚动事件里逐个算 offsetTop 便宜，也不会在长文里抖。
 */
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { Link2 } from '@lucide/vue'
import { preview, shareItem } from '../composables/usePageMeta'
import { scrollToElement } from '../utils/scroll'

import type { MarkdownHeading } from '../composables/useMarkdown'

const props = defineProps<{ headings: MarkdownHeading[] }>()

const open = ref(false)
const toggle = ref<HTMLButtonElement>()
function close() {
  open.value = false
  toggle.value?.focus({ preventScroll: true })
}
const activeId = ref<string | null>(null)
let observer: IntersectionObserver | null = null

function teardown(): void {
  observer?.disconnect()
  observer = null
}

function setup(): void {
  teardown()
  if (!props.headings.length || typeof IntersectionObserver === 'undefined') return

  // 记录「哪些标题当前在视口里」，取其中最靠上的作为当前章节
  const visible = new Set<string>()
  observer = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        const id = entry.target.id
        if (entry.isIntersecting) visible.add(id)
        else visible.delete(id)
      }
      // 按 headings 顺序取第一个可见的（即最靠上的那节）
      const first = props.headings.find((heading) => visible.has(heading.id))
      if (first) activeId.value = first.id
    },
    // 上边距留出悬浮导航的高度，避免标题刚滑到导航下面就判定为「当前」
    { rootMargin: '-96px 0px -60% 0px' },
  )

  for (const heading of props.headings) {
    const element = document.getElementById(heading.id)
    if (element) observer.observe(element)
  }
}

function shareHeading(heading: MarkdownHeading) {
  const page = preview.value
  if (!page) return
  shareItem({ ...page, title: heading.text + ' · ' + page.title, url: page.url + '#' + heading.id })
}

function scrollTo(id: string): void {
  const element = document.getElementById(id)
  if (!element) return
  activeId.value = id
  open.value = false
  element.tabIndex = -1
  element.focus({ preventScroll: true })
  scrollToElement(element)
}

onMounted(setup)
// 正文异步到达：headings 从空变有之后要重新绑定
watch(() => props.headings, setup, { deep: false })
onBeforeUnmount(teardown)
</script>

<template>
  <nav v-if="headings.length" class="toc" aria-label="文章目录" :class="{ 'is-open': open }" @keydown.esc="close"
    @focusout="!($event.currentTarget as HTMLElement).contains($event.relatedTarget as Node | null) && (open = false)">
    <button ref="toggle" class="button toc__toggle" type="button" :aria-expanded="open"
      aria-controls="post-sections" @click="open = !open">{{ open ? '收起' : '目录' }}</button>
    <p class="toc__title">目录</p>
    <ul id="post-sections" class="toc__list">
      <li v-for="heading in headings" :key="heading.id">
        <button
          class="toc__link"
          :class="{ 'toc__link--sub': heading.level === 3, 'is-active': activeId === heading.id }"
          type="button"
          :aria-current="activeId === heading.id ? 'location' : undefined"
          @click="scrollTo(heading.id)"
        >
          {{ heading.text }}
        </button>
        <button class="section-share" type="button" :aria-label="'分享章节 ' + heading.text" title="分享章节" aria-haspopup="dialog" @click="shareHeading(heading)">
          <Link2 :size="16" aria-hidden="true" />
        </button>
      </li>
    </ul>
  </nav>
</template>

<style scoped>
.toc {
  margin: 0 0 var(--space-6);
  padding: var(--space-4);
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-md);
  background: var(--color-surface);
  box-shadow: var(--shadow-card);
}

.toc__title {
  margin: 0 0 var(--space-2);
  font-size: var(--text-xs);
  font-weight: 600;
  letter-spacing: 0.08em;
  color: var(--color-text-dim);
}

.toc__list {
  margin: 0;
  padding: 0;
  list-style: none;
  border-left: 1px solid var(--color-border-soft);
}

.toc__list li { display: flex; align-items: center; }
.section-share {
  flex: none; width: 44px; height: 44px; display: grid; place-items: center; cursor: pointer;
  background: transparent; border: none; border-radius: var(--radius-sm); color: var(--color-text-muted);
}
.section-share:hover, .section-share:focus-visible { background: var(--color-hover); color: var(--color-accent); }
.toc__link {
  min-width: 0; overflow-wrap: anywhere; min-height: 44px;
  display: block;
  width: 100%;
  padding: 0.3rem 0.65rem;
  margin-left: -1px;
  border: none;
  border-left: 2px solid transparent;
  border-radius: 0 var(--radius-xs) var(--radius-xs) 0;
  background: none;
  font-family: inherit;
  font-size: 0.875rem;
  line-height: 1.5;
  color: var(--color-text-muted);
  text-align: left;
  cursor: pointer;
  transition:
    color 0.15s ease,
    border-color 0.15s ease,
    background-color 0.15s ease;
}

.toc__link:hover {
  color: var(--color-text);
  background: var(--color-hover);
}

/* 三级标题缩进一档，层级一眼可辨 */
.toc__link--sub {
  padding-left: 1.35rem;
  font-size: 0.8125rem;
}

.toc__link.is-active {
  border-left-color: var(--color-accent);
  background: var(--color-accent-soft);
  color: var(--color-accent);
  font-weight: 500;
}
.toc__toggle { display: none; }
@media (max-width: 65.999rem) {
  .toc {
    position: fixed;
    z-index: var(--z-dropdown);
    right: 1rem;
    bottom: calc(5rem + env(safe-area-inset-bottom));
    margin: 0;
    padding: 0;
  }
  .toc__title, .toc:not(.is-open) .toc__list { display: none; }
  .toc__toggle { display: block; margin-left: auto; min-height: 2.75rem; }
  .toc__list {
    width: min(20rem, 86vw);
    max-height: 48dvh;
    overflow: auto;
    overscroll-behavior: contain;
    padding: var(--space-2);
  }
  .toc__link { min-height: 2.75rem; overflow-wrap: anywhere; }
}
@media(max-width:65.999rem) and (prefers-reduced-motion:no-preference) {
  .toc.is-open .toc__list { animation:toc-reveal .22s var(--ease-out); }
}
@keyframes toc-reveal { from { opacity:0; transform:translateY(6px); } }
</style>
