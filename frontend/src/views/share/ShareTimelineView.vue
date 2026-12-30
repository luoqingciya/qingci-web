<script setup lang="ts">
import { MessagesSquare, Share2 } from '@lucide/vue'
/**
 * 生活分享时间线（规划书 9.3：时间线流 + 图片墙）。
 *
 * 正文按**纯文本**渲染（`white-space: pre-wrap`），不走 Markdown——
 * 分享用的是简单文本框，规划书未要求 Markdown，因此也不使用 v-html。
 */
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'

import { fetchShare, fetchShares } from '../../api/share'
import type { Share } from '../../api/types'
import ContentPage from '../../components/ContentPage.vue'
import Pagination from '../../components/Pagination.vue'
import PageState from '../../components/PageState.vue'
import ImageLightbox from '../../components/ImageLightbox.vue'
import { areaPath } from '../../utils/nav'
import { beginPage, makePreview, setPageMeta, shareItem } from '../../composables/usePageMeta'
import { formatDateTime } from '../../utils/format'
import { buildImageSrcset } from '../../utils/image'

const PAGE_SIZE = 20

const route = useRoute()
const router = useRouter()

const shares = ref<Share[]>([])
const total = ref(0)
const loading = ref(true)
const error = ref<string | null>(null)

/** 灯箱状态；`null` 表示关闭。网格里用缩略图，点开的大图用原图。 */
const lightbox = ref<{ images: string[]; index: number } | null>(null)

function openLightbox(images: string[], index: number): void {
  lightbox.value = { images, index }
}

function onLightboxNavigate(index: number): void {
  if (lightbox.value) lightbox.value.index = index
}

/**
 * 网格里图片的实际显示宽度，用于 `sizes`。
 *
 * 单图最宽约 30rem（480px），此时 400px 的缩略图在高分屏上会糊，所以让浏览器去选
 * 原图；两图与三图都远小于 400px，会选缩略图——一页 20 条、每条最多 9 图，
 * 省下的流量很可观。
 */
function imageSizes(count: number): string {
  if (count === 1) return '(max-width: 46rem) 100vw, 480px'
  if (count === 2) return '(max-width: 46rem) 50vw, 240px'
  return '(max-width: 46rem) 33vw, 160px'
}

const detail = route.name === 'share-moment'
const momentId = String(route.params.id || '')

function momentPage(item: Share) {
  const url = new URL(areaPath('share', '/moment/' + item.id), location.origin).href
  return {
    title: '生活分享', url, type: 'article', image: item.images[0],
    description: [...(item.content.trim() || '记录当下的状态。')].slice(0, 200).join(''),
  }
}

function shareMoment(item: Share) {
  const meta = momentPage(item)
  shareItem(makePreview(meta, meta.url))
}

const page = computed(() => Math.max(1, Number(route.query.page ?? 1) || 1))
const activeMood = computed(() => String(route.query.mood ?? '').trim())
const totalPages = computed(() => Math.max(1, Math.ceil(total.value / PAGE_SIZE)))
let loadRequestId = 0

async function load(): Promise<void> {
  const reqId = ++loadRequestId
  loading.value = true
  error.value = null
  lightbox.value = null
  try {
    if (detail) {
      const id = Number(momentId)
      if (!Number.isSafeInteger(id) || id < 1 || String(id) !== momentId) throw new Error('动态地址无效')
      const item = await fetchShare(id)
      if (reqId !== loadRequestId || route.params.id !== momentId) return
      shares.value = [item]
      total.value = 1
      beginPage(true)
      setPageMeta(momentPage(item))
      return
    }
    const data = await fetchShares({
      page: page.value,
      page_size: PAGE_SIZE,
      mood: activeMood.value || undefined,
    })
    if (reqId !== loadRequestId) return
    shares.value = data.items
    total.value = data.total
  } catch (err) {
    if (reqId !== loadRequestId) return
    if (detail && route.params.id === momentId) {
      beginPage(false)
      setPageMeta({ title: '动态不可用' })
    }
    error.value = err instanceof Error ? err.message : '加载失败'
  } finally {
    if (reqId === loadRequestId) loading.value = false
  }
}

function toggleMood(mood: string): void {
  const next = activeMood.value === mood ? undefined : mood
  void router.push({ name: 'share', query: { ...route.query, mood: next, page: undefined } })
}

function clearMood(): void {
  void router.push({ query: { ...route.query, mood: undefined, page: undefined } })
}

function goToPage(next: number): void {
  void router.push({ query: { ...route.query, page: next } })
}

onMounted(() => {
  if (!detail) setPageMeta({ list: 'share', title: '生活分享', description: '记录当下的状态。' })
  void load()
})

watch(() => [route.query.page, route.query.mood], load)
</script>

<template>
  <ContentPage area="share">
    <div class="head">
      <h1 class="title">生活分享</h1>
      <RouterLink v-if="detail" class="button" :to="{ name: 'share' }">全部动态</RouterLink>
      <div v-else-if="activeMood" class="mood-filter">
        <span class="mood-filter__label">心情筛选：{{ activeMood }}</span>
        <button class="chip" type="button" @click="clearMood">查看全部</button>
      </div>
    </div>

    <PageState v-if="loading" list kind="loading" title="正在加载动态" />
    <PageState v-else-if="error" kind="error" title="动态加载失败" :description="error" action-label="重试" @action="load" />
    <PageState
      v-else-if="!shares.length"
      kind="empty" :icon="MessagesSquare"
      :title="activeMood ? '没有匹配的动态' : page > 1 ? '这一页没有动态' : '还没有动态'"
      :description="
        activeMood
          ? `心情「${activeMood}」下暂无记录。`
          : page > 1
            ? '可以回到第 1 页查看最新动态。'
            : '新的生活记录会显示在这里。'
      "
      :action-label="activeMood ? '查看全部动态' : page > 1 ? '回到第 1 页' : undefined"
      @action="activeMood ? clearMood() : goToPage(1)"
    />

    <template v-else>
      <ol class="timeline">
        <li v-for="(share,i) in shares" :key="share.id" class="entry" :style="{ '--row': i }">
          <div class="entry__dot" />
          <div class="entry__body">
            <div class="entry__meta">
              <RouterLink class="moment-date" :to="{ name: 'share-moment', params: { id: share.id } }">
                <time :datetime="share.created_at ?? undefined">{{ formatDateTime(share.created_at) }}</time>
              </RouterLink>
              <button
                v-if="share.mood"
                class="mood"
                :class="{ 'is-active': activeMood === share.mood }"
                type="button"
                :aria-pressed="activeMood === share.mood"
                :title="activeMood === share.mood ? '点击取消心情筛选' : `只看「${share.mood}」心情`"
                @click="toggleMood(share.mood)"
              >
                {{ share.mood }}
              </button>
              <button type="button" class="moment-share" aria-label="分享这条动态" aria-haspopup="dialog" @click="shareMoment(share)">
                <Share2 :size="16" aria-hidden="true" /> 分享
              </button>
            </div>

            <p v-if="share.content" class="entry__text">{{ share.content }}</p>

            <div
              v-if="share.images.length"
              class="grid"
              :class="`grid--${Math.min(share.images.length, 9)}`"
            >
              <button
                v-for="(image, index) in share.images"
                :key="image"
                class="grid__cell"
                type="button"
                :aria-label="`查看第 ${index + 1} 张图片`"
                @click="openLightbox(share.images, index)"
              >
                <img
                  class="grid__image"
                  :src="image"
                  :srcset="buildImageSrcset(image) ?? undefined"
                  :sizes="imageSizes(share.images.length)"
                  alt=""
                  loading="lazy"
                  decoding="async"
                />
              </button>
            </div>
          </div>
        </li>
      </ol>

      <Pagination
        :page="page"
        :total-pages="totalPages"
        @change="goToPage"
      />
    </template>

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
.moment-date, .moment-share { display: inline-flex; gap: .45rem; min-height: 44px; align-items: center; color: inherit; }
.moment-share { margin-left: auto; padding: 0 .5rem; border: 0; background: transparent; font: inherit; cursor: pointer; }
.moment-share:hover, .moment-date:hover { color: var(--color-accent); }
.head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  margin-bottom: 1.5rem;
}

.title {
  margin: 0;
  font-size: 1.5rem;
  font-weight: 600;
}

.mood-filter {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  font-size: var(--text-xs);
  color: var(--color-text-muted);
}

.mood-filter__label {
  color: var(--color-accent);
}

.hint {
  color: var(--color-text-muted);
}

.hint--error {
  color: var(--color-danger);
}

.timeline {
  margin: 0;
  padding: 0 0 0 1.5rem;
  list-style: none;
  /* 竖线用主体描边色而不是 -soft：0.12 的金在纯黑上几乎不可见，
     时间线会退化成「一串孤立的点」。 */
  border-left: 1px solid var(--color-border);
}

.entry {
  position: relative;
  padding-bottom: var(--space-5);
}

.entry:last-child {
  padding-bottom: 0;
}

.entry__body {
  padding: var(--space-3) 0 var(--space-6);
}
.entry:not(:last-child) .entry__body {
  border-bottom: 1px solid var(--color-border-soft);
}
.mood.is-active::before { content: '✓ '; }

.entry__dot {
  position: absolute;
  top: 1.25rem;
  left: -1.5rem;
  width: 0.55rem;
  height: 0.55rem;
  margin-left: -0.3rem;
  border-radius: 50%;
  background: var(--color-accent);
  /* 外圈让点与竖线之间有一层「晕」，避免看起来像线上的一个缺口 */
  box-shadow: 0 0 0 3px var(--color-accent-soft);
}

.entry__meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  margin-bottom: 0.5rem;
  font-size: var(--text-xs);
  color: var(--color-text-dim);
  font-variant-numeric: tabular-nums;
}

.mood {
  min-height: 2rem;
  padding: 0.1rem 0.5rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-pill);
  background: transparent;
  color: inherit;
  font-size: inherit;
  cursor: pointer;
  transition:
    border-color 0.16s ease,
    color 0.16s ease,
    background 0.16s ease;
}

.mood:hover {
  border-color: var(--color-accent-border);
  color: var(--color-accent);
}

.mood.is-active {
  border-color: var(--color-accent-border);
  background: var(--color-accent-soft);
  color: var(--color-accent);
}

.entry__text {
  margin: 0;
  font-size: 0.9375rem;
  line-height: 1.8;
  color: var(--color-text);
  /* 纯文本渲染，保留换行 */
  white-space: pre-wrap;
  word-break: break-word;
}

.grid {
  display: grid;
  gap: var(--space-2);
  margin-top: var(--space-3);
  max-width: 32rem;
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

/* 格子做成按钮：可聚焦、可回车打开，比给 <img> 挂 click 更可访问 */
.grid__cell {
  min-width: 0;
  display: block;
  padding: 0;
  border: none;
  background: none;
  cursor: zoom-in;
}

.grid__image {
  display: block;
  width: 100%;
  aspect-ratio: 1 / 1;
  border-radius: var(--radius-sm);
  object-fit: cover;
  transition: opacity 0.2s ease;
}

.grid__cell:hover .grid__image {
  opacity: 0.88;
}

/* 单图保持原比例：1:1 是为了多图对齐，套在单图上会把竖图裁掉大半。
   固定 3:2 容器 + `contain` 既完整显示图片，又避免加载前后的高度跳动（CLS）。 */
.grid--1 .grid__image {
  aspect-ratio: 3 / 2;
  object-fit: contain;
  background: var(--color-surface-soft);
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
  font-size: 0.8125rem;
}

.pager__info {
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}

.timeline { margin-left:.5rem; }
.entry__dot { top:1.48rem; }
.entry__meta { min-height:2rem; font-size:var(--text-sm); }
.entry__body { overflow-wrap:anywhere; }
.entry__text { line-height:1.9; }
.mood { color:var(--color-accent); font-size:var(--text-xs); padding-inline:.8rem; }
@media(prefers-reduced-motion:no-preference) {
  .entry__dot { transition:transform .24s var(--ease-out),box-shadow .24s; }
  .entry:is(:focus-within,:hover) .entry__dot { transform:scale(1.25); box-shadow:0 0 0 6px var(--color-accent-soft); }
}

</style>
