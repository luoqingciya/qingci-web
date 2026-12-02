<script setup lang="ts">
/** 后台分享管理：列表、编辑、删除、转为博客草稿（规划书 9.7）。 */
import { computed, onMounted, ref, watch } from 'vue'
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

const page = computed(() => Number(route.query.page ?? 1) || 1)
const totalPages = computed(() => Math.max(1, Math.ceil(total.value / PAGE_SIZE)))

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    const data = await fetchShares({ page: page.value, page_size: PAGE_SIZE })
    shares.value = data.items.filter((item) => !isPending(item.id))
    total.value = data.total
  } catch (err) {
    error.value = err instanceof Error ? err.message : '加载失败'
  } finally {
    loading.value = false
  }
}

function goToPage(next: number): void {
  void router.push({ path: areaPath('admin', '/shares'), query: { page: next } })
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
      void load()
    },
    onFail: () => {
      total.value += 1
      void load()
    },
  })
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

watch(() => route.query.page, load)
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <div class="head">
      <h1 class="title">动态管理</h1>
      <RouterLink class="button button--primary" :to="areaPath('admin', '/shares/new')">发动态</RouterLink>
    </div>

    <p v-if="error && shares.length" class="alert">{{ error }}</p>

    <PageState v-if="loading" kind="loading" title="正在加载动态" />
    <PageState
      v-else-if="error"
      kind="error"
      title="动态加载失败"
      :description="error"
      action-label="重试"
      @action="load"
    />
    <PageState
      v-else-if="!shares.length"
      kind="empty"
      title="还没有动态"
      description="点右上角「发动态」记录当下想法。"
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
            转为博客草稿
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
  margin: 0;
  font-size: var(--text-base);
  line-height: 1.8;
  white-space: pre-wrap;
  word-break: break-word;
}

.item__actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.1rem;
  white-space: nowrap;
}

/* 操作链接加大点击区（全局 `.link` 只有 23px 高） */
.item__actions .link {
  padding: 0.3rem 0.45rem;
  border-radius: var(--radius-sm);
}

.item__actions .link:hover {
  background: rgba(255, 255, 255, 0.05);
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
