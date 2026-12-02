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
import { scrollToElement } from '../utils/scroll'

import type { MarkdownHeading } from '../composables/useMarkdown'

const props = defineProps<{ headings: MarkdownHeading[] }>()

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

function scrollTo(id: string): void {
  const element = document.getElementById(id)
  if (!element) return
  activeId.value = id
  scrollToElement(element)
}

onMounted(setup)
// 正文异步到达：headings 从空变有之后要重新绑定
watch(() => props.headings, setup, { deep: false })
onBeforeUnmount(teardown)
</script>

<template>
  <nav v-if="headings.length" class="toc" aria-label="文章目录">
    <p class="toc__title">目录</p>
    <ul class="toc__list">
      <li v-for="heading in headings" :key="heading.id">
        <button
          class="toc__link"
          :class="{ 'toc__link--sub': heading.level === 3, 'is-active': activeId === heading.id }"
          type="button"
          @click="scrollTo(heading.id)"
        >
          {{ heading.text }}
        </button>
      </li>
    </ul>
  </nav>
</template>

<style scoped>
.toc {
  margin: 0 0 1.5rem;
  padding: 0.75rem 1rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-sm);
  background: var(--color-surface-soft);
}

.toc__title {
  margin: 0 0 0.5rem;
  font-size: 0.8125rem;
  font-weight: 600;
  color: var(--color-text-muted);
}

.toc__list {
  margin: 0;
  padding: 0;
  list-style: none;
}

.toc__link {
  display: block;
  width: 100%;
  padding: 0.2rem 0;
  border: none;
  background: none;
  font-family: inherit;
  font-size: 0.875rem;
  line-height: 1.6;
  color: var(--color-text-muted);
  text-align: left;
  cursor: pointer;
  transition: color 0.15s ease;
}

.toc__link:hover {
  color: var(--color-text);
}

/* 三级标题缩进一档，层级一眼可辨 */
.toc__link--sub {
  padding-left: 1rem;
  font-size: 0.8125rem;
}

.toc__link.is-active {
  color: var(--color-accent);
}
</style>
