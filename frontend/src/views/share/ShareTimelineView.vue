<script setup lang="ts">
/**
 * 生活分享时间线（规划书 9.3：时间线流 + 图片墙）。
 *
 * 正文按**纯文本**渲染（`white-space: pre-wrap`），不走 Markdown——
 * 分享用的是简单文本框，规划书未要求 Markdown，因此也不使用 v-html。
 */
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'

import { fetchShares } from '../../api/share'
import type { Share } from '../../api/types'
import ContentPage from '../../components/ContentPage.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { formatDateTime } from '../../utils/format'

const PAGE_SIZE = 20

const route = useRoute()
const router = useRouter()

const shares = ref<Share[]>([])
const total = ref(0)
const loading = ref(true)
const error = ref<string | null>(null)

const page = computed(() => Number(route.query.page ?? 1) || 1)
const totalPages = computed(() => Math.max(1, Math.ceil(total.value / PAGE_SIZE)))

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    const data = await fetchShares({ page: page.value, page_size: PAGE_SIZE })
    shares.value = data.items
    total.value = data.total
  } catch (err) {
    error.value = err instanceof Error ? err.message : '加载失败'
  } finally {
    loading.value = false
  }
}

function goToPage(next: number): void {
  void router.push({ query: { ...route.query, page: next } })
}

onMounted(() => {
  setPageMeta({ title: '生活分享', description: '记录当下的状态。' })
  void load()
})

watch(() => route.query.page, load)
</script>

<template>
  <ContentPage area="share">
    <h1 class="title">生活分享</h1>

    <p v-if="loading" class="hint">加载中…</p>
    <p v-else-if="error" class="hint hint--error">{{ error }}</p>
    <p v-else-if="!shares.length" class="hint">还没有动态。</p>

    <ol v-else class="timeline">
      <li v-for="share in shares" :key="share.id" class="entry">
        <div class="entry__dot" />
        <div class="entry__body">
          <div class="entry__meta">
            <time>{{ formatDateTime(share.created_at) }}</time>
            <span v-if="share.mood" class="mood">{{ share.mood }}</span>
          </div>

          <p v-if="share.content" class="entry__text">{{ share.content }}</p>

          <div
            v-if="share.images.length"
            class="grid"
            :class="`grid--${Math.min(share.images.length, 9)}`"
          >
            <img
              v-for="image in share.images"
              :key="image"
              class="grid__image"
              :src="image"
              alt=""
              loading="lazy"
            />
          </div>
        </div>
      </li>
    </ol>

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
.title {
  margin: 0 0 1.5rem;
  font-size: 1.5rem;
  font-weight: 600;
}

.hint {
  color: var(--color-text-muted);
}

.hint--error {
  color: #f7768e;
}

.timeline {
  margin: 0;
  padding: 0 0 0 1.5rem;
  list-style: none;
  border-left: 1px solid rgba(255, 255, 255, 0.08);
}

.entry {
  position: relative;
  padding-bottom: 2.25rem;
}

.entry:last-child {
  padding-bottom: 0;
}

.entry__dot {
  position: absolute;
  top: 0.45rem;
  left: -1.5rem;
  width: 0.5rem;
  height: 0.5rem;
  margin-left: -0.28rem;
  border-radius: 50%;
  background: var(--color-accent);
}

.entry__meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  margin-bottom: 0.5rem;
  font-size: 0.75rem;
  color: rgba(154, 160, 166, 0.9);
}

.mood {
  padding: 0.1rem 0.5rem;
  border: 1px solid var(--color-border);
  border-radius: 999px;
}

.entry__text {
  margin: 0;
  font-size: 0.9375rem;
  line-height: 1.8;
  color: rgba(232, 234, 237, 0.92);
  /* 纯文本渲染，保留换行 */
  white-space: pre-wrap;
  word-break: break-word;
}

.grid {
  display: grid;
  gap: 0.35rem;
  margin-top: 0.75rem;
  max-width: 30rem;
}

.grid--1 {
  grid-template-columns: 1fr;
}

.grid--2,
.grid--4 {
  grid-template-columns: repeat(2, 1fr);
}

.grid--3,
.grid--5,
.grid--6,
.grid--7,
.grid--8,
.grid--9 {
  grid-template-columns: repeat(3, 1fr);
}

.grid__image {
  width: 100%;
  aspect-ratio: 1 / 1;
  border-radius: 0.375rem;
  object-fit: cover;
}

.pager {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 1rem;
  margin-top: 2.5rem;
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
