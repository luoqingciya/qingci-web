<script setup lang="ts">
/** 后台分享管理：列表、编辑、删除、转为博客草稿（规划书 9.7）。 */
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'

import { createPostFromShare } from '../../api/blog'
import { deleteShare, fetchShares } from '../../api/share'
import type { Share } from '../../api/types'
import ContentPage from '../../components/ContentPage.vue'
import PageState from '../../components/PageState.vue'
import Pagination from '../../components/Pagination.vue'
import AdminNav from '../../components/AdminNav.vue'
import { useDialog } from '../../composables/useDialog'
import { useDelayedDelete } from '../../composables/useDelayedDelete'
import { useToast } from '../../composables/useToast'
import { setPageMeta } from '../../composables/usePageMeta'
import { formatDateTime } from '../../utils/format'
import { areaPath } from '../../utils/nav'

const PAGE_SIZE = 20

const route = useRoute()
const router = useRouter()
const toast = useToast()

const dialog = useDialog()

const shares = ref<Share[]>([])
const total = ref(0)
const loading = ref(true)
const busyId = ref<number | null>(null)
const error = ref<string | null>(null)

// 删除走「延迟提交 + 撤销」，load() 需用 isPending 过滤（见 composable 说明）
const { isPending, scheduleDelete } = useDelayedDelete(deleteShare)

const page = computed(() => Math.max(1, Number(route.query.page ?? 1) || 1))
const keywordQuery = computed(() => String(route.query.keyword ?? '').trim())
const searchInput = ref(keywordQuery.value)
const totalPages = computed(() => Math.max(1, Math.ceil(total.value / PAGE_SIZE)))

let loadRequestId = 0
let searchTimer: number | undefined

async function load(options: { silent?: boolean } = {}): Promise<void> {
  const reqId = ++loadRequestId
  const silent = options.silent ?? false
  if (!silent && shares.value.length === 0) {
    loading.value = true
  }
  error.value = null
  try {
    const data = await fetchShares({
      page: page.value,
      page_size: PAGE_SIZE,
      ...(keywordQuery.value ? { keyword: keywordQuery.value } : {}),
    })
    if (reqId !== loadRequestId) return
    shares.value = data.items.filter((item) => !isPending(item.id))
    total.value = data.total
  } catch (err) {
    if (reqId !== loadRequestId) return
    const msg = err instanceof Error ? err.message : '加载失败'
    if (shares.value.length > 0) {
      toast.error(msg)
    } else {
      error.value = msg
    }
  } finally {
    if (reqId === loadRequestId) loading.value = false
  }
}

function goToPage(next: number): void {
  void router.push({
    path: areaPath('admin', '/shares'),
    query: {
      ...(keywordQuery.value ? { keyword: keywordQuery.value } : {}),
      page: next,
    },
  })
}

function applySearch(): void {
  if (searchTimer !== undefined) window.clearTimeout(searchTimer)
  const trimmed = searchInput.value.trim()
  if (trimmed === keywordQuery.value) return
  void router.push({
    path: areaPath('admin', '/shares'),
    query: trimmed ? { keyword: trimmed } : {},
  })
}

function onSearchInput(): void {
  if (searchTimer !== undefined) window.clearTimeout(searchTimer)
  searchTimer = window.setTimeout(applySearch, 300)
}

function clearSearch(): void {
  searchInput.value = ''
  applySearch()
}

function stepBackIfEmpty(): void {
  if (shares.value.length === 0 && page.value > 1) {
    void router.replace({
      path: areaPath('admin', '/shares'),
      query: {
        ...(keywordQuery.value ? { keyword: keywordQuery.value } : {}),
        page: page.value - 1,
      },
    })
  }
}

async function remove(share: Share): Promise<void> {
  if (
      !(await dialog.confirm({
        title: '删除这条动态？',
        message: '删除后 6 秒内可以撤销。',
        tone: 'danger',
        confirmText: '删除',
      }))
    )
      return
  const index = shares.value.findIndex((item) => item.id === share.id)
  if (index === -1) return
  shares.value.splice(index, 1)
  total.value = Math.max(0, total.value - 1)

  scheduleDelete(share.id, {
    label: '已删除这条动态',
    onUndo: () => {
      total.value += 1
      void load({ silent: true })
    },
    onFail: () => {
      total.value += 1
      void load({ silent: true })
    },
  })
  stepBackIfEmpty()
}

/** 转为博客草稿：补一个标题即可，分类与标签可在编辑器里再补。 */
async function toPost(share: Share): Promise<void> {
  const fallback = (share.content.split('\n')[0] ?? '').slice(0, 60) || '未命名文章'
  const title = await dialog.promptOne({
    title: '转为博客文章',
    label: '文章标题',
    value: fallback,
    confirmText: '创建草稿',
  })
  if (!title?.trim()) return

  busyId.value = share.id
  error.value = null
  try {
    const post = await createPostFromShare({ share_id: share.id, title: title.trim() })
    toast.success(`已生成草稿《${post.title}》`)
    await router.push(areaPath('admin', `/posts/${post.id}`))
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '转换失败')
  } finally {
    busyId.value = null
  }
}

onMounted(() => {
  setPageMeta({ title: '动态管理' })
  void load()
})

onUnmounted(() => {
  if (searchTimer !== undefined) window.clearTimeout(searchTimer)
})

watch(
  () => [route.query.page, route.query.keyword],
  () => {
    searchInput.value = keywordQuery.value
    void load()
  },
)
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <div class="head">
      <h1 class="title">动态管理</h1>
      <RouterLink class="button button--primary" :to="areaPath('admin', '/shares/new')">发动态</RouterLink>
    </div>

    <div class="toolbar">
      <form class="search" @submit.prevent="applySearch">
        <input
          v-model="searchInput"
          class="input"
          type="search"
          maxlength="100"
          placeholder="搜索动态内容或心情…"
          aria-label="搜索动态"
          @input="onSearchInput"
          @search="applySearch"
        />
        <button v-if="searchInput" class="link" type="button" @click="clearSearch">清除</button>
      </form>
      <span v-if="!loading && shares.length" class="total">共 {{ total }} 条</span>
    </div>

    <PageState v-if="loading" kind="loading" title="正在加载动态" />
    <PageState
      v-else-if="error && !shares.length"
      kind="error"
      title="动态加载失败"
      :description="error"
      action-label="重试"
      @action="load"
    />
    <PageState
      v-else-if="!shares.length"
      kind="empty"
      :title="keywordQuery ? `没有匹配「${keywordQuery}」的动态` : '还没有动态'"
      :description="keywordQuery ? '换个关键词试试，或清除搜索条件。' : '点右上角「发动态」记录当下想法。'"
      :action-label="keywordQuery ? '清除筛选' : undefined"
      @action="clearSearch"
    />

    <ul v-else class="list">
      <li v-for="share in shares" :key="share.id" class="item">
        <div class="item__main">
          <p class="item__meta">
            <time>{{ formatDateTime(share.created_at) }}</time>
            <span v-if="share.mood" class="mood">{{ share.mood }}</span>
            <span v-if="share.images.length">· {{ share.images.length }} 张图</span>
          </p>
          <p class="item__text">{{ share.content || '（仅图片）' }}</p>
          <div v-if="share.images.length" class="thumbs">
            <img
              v-for="img in share.images.slice(0, 4)"
              :key="img"
              class="thumbs__img"
              :src="img"
              alt=""
              loading="lazy"
            />
            <span v-if="share.images.length > 4" class="thumbs__more">
              +{{ share.images.length - 4 }}
            </span>
          </div>
        </div>
        <div class="item__actions">
          <RouterLink class="link" :to="areaPath('admin', `/shares/${share.id}`)">
            编辑
          </RouterLink>
          <button
            class="link"
            type="button"
            :disabled="busyId === share.id"
            @click="toPost(share)"
          >
            {{ busyId === share.id ? '转换中…' : '转为博客草稿' }}
          </button>
          <button
            class="link link--danger"
            type="button"
            :disabled="busyId === share.id"
            @click="remove(share)"
          >
            删除
          </button>
        </div>
      </li>
    </ul>

    <Pagination
      :page="page"
      :total-pages="totalPages"
      @change="goToPage"
    />
  </ContentPage>
</template>

<style scoped>
.toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.75rem 1rem;
  margin-bottom: 1rem;
}

.search {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  flex: 1 1 18rem;
  max-width: 28rem;
  min-width: 0;
}

.search .input {
  flex: 1;
  min-width: 0;
}

.total {
  margin-left: auto;
  font-size: var(--text-xs);
  color: var(--color-text-dim);
  font-variant-numeric: tabular-nums;
}

.list {
  margin: 0;
  padding: 0;
  list-style: none;
}

.item {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  justify-content: space-between;
  gap: 1rem;
  padding: 1rem 0.6rem;
  border-bottom: 1px solid var(--color-border-soft);
  border-radius: var(--radius-sm);
  transition: background 0.16s ease;
}

.item:last-child {
  border-bottom: none;
}

.item:hover {
  background: rgba(255, 255, 255, 0.025);
}

.item__main {
  flex: 1;
  min-width: 14rem;
}

.item__meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  margin: 0 0 0.45rem;
  font-size: var(--text-xs);
  color: var(--color-text-dim);
  font-variant-numeric: tabular-nums;
}

.mood {
  padding: 0.1rem 0.5rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-pill);
  color: var(--color-text-muted);
}

.item__text {
  display: -webkit-box;
  margin: 0;
  overflow: hidden;
  font-size: var(--text-base);
  line-height: 1.8;
  white-space: pre-wrap;
  word-break: break-word;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 4;
}

.thumbs {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.4rem;
  margin-top: 0.55rem;
}

.thumbs__img {
  width: 3.25rem;
  height: 3.25rem;
  border-radius: var(--radius-xs);
  border: 1px solid var(--color-border-soft);
  object-fit: cover;
}

.thumbs__more {
  font-size: var(--text-xs);
  color: var(--color-text-dim);
  padding: 0 0.35rem;
}

.item__actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.15rem;
  white-space: nowrap;
}

.alert {
  margin: 0 0 1rem;
  padding: 0.6rem 0.8rem;
  font-size: var(--text-sm);
}

.ok {
  margin: 0 0 1rem;
  font-size: var(--text-sm);
  color: var(--color-ok);
}

@media (max-width: 48rem) {
  .item__actions {
    width: 100%;
    justify-content: flex-end;
  }
}
</style>
