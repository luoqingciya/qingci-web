<script setup lang="ts">
/** 后台分享管理：列表、编辑、删除、转为博客草稿（规划书 9.7）。 */
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'

import { createPostFromShare } from '../../api/blog'
import { deleteShare, fetchShares } from '../../api/share'
import type { Share } from '../../api/types'
import ContentPage from '../../components/ContentPage.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { formatDateTime } from '../../utils/format'
import { areaPath } from '../../utils/nav'

const PAGE_SIZE = 20

const route = useRoute()
const router = useRouter()

const shares = ref<Share[]>([])
const total = ref(0)
const loading = ref(true)
const busyId = ref<number | null>(null)
const error = ref<string | null>(null)
const notice = ref<string | null>(null)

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
  void router.push({ path: areaPath('admin', '/shares'), query: { page: next } })
}

async function remove(share: Share): Promise<void> {
  if (!window.confirm('删除这条动态？该操作不可撤销。')) return
  busyId.value = share.id
  error.value = null
  try {
    await deleteShare(share.id)
    await load()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '删除失败'
  } finally {
    busyId.value = null
  }
}

/** 转为博客草稿：补一个标题即可，分类与标签可在编辑器里再补。 */
async function toPost(share: Share): Promise<void> {
  const fallback = (share.content.split('\n')[0] ?? '').slice(0, 60) || '未命名文章'
  const title = window.prompt('文章标题', fallback)
  if (!title?.trim()) return

  busyId.value = share.id
  error.value = null
  notice.value = null
  try {
    const post = await createPostFromShare({ share_id: share.id, title: title.trim() })
    notice.value = `已生成草稿《${post.title}》`
    await router.push(areaPath('admin', `/posts/${post.id}`))
  } catch (err) {
    error.value = err instanceof Error ? err.message : '转换失败'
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
    <div class="head">
      <h1 class="title">动态管理</h1>
      <div class="head__actions">
        <RouterLink class="ghost" :to="areaPath('admin', '/posts')">文章管理</RouterLink>
        <RouterLink class="ghost" :to="areaPath('admin', '/security')">安全设置</RouterLink>
        <RouterLink class="primary" :to="areaPath('admin', '/shares/new')">发动态</RouterLink>
      </div>
    </div>

    <p v-if="error" class="alert">{{ error }}</p>
    <p v-else-if="notice" class="ok">{{ notice }}</p>

    <p v-if="loading" class="hint">加载中…</p>
    <p v-else-if="!shares.length" class="hint">还没有动态，点右上角发一条。</p>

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

    <nav v-if="totalPages > 1" class="pager">
      <button class="pager__button" type="button" :disabled="page <= 1" @click="goToPage(page - 1)">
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
.head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 1rem;
  margin-bottom: 1.25rem;
}

.title {
  margin: 0;
  font-size: 1.5rem;
  font-weight: 600;
}

.head__actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
}

.ghost {
  padding: 0.4rem 0.9rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}

.ghost:hover {
  color: var(--color-text);
}

.primary {
  padding: 0.4rem 1rem;
  border: 1px solid var(--color-accent);
  border-radius: 0.375rem;
  font-size: 0.8125rem;
  color: var(--color-accent);
}

.hint {
  color: var(--color-text-muted);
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
  padding: 1rem 0;
  border-bottom: 1px solid rgba(255, 255, 255, 0.06);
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
  margin: 0 0 0.4rem;
  font-size: 0.75rem;
  color: rgba(154, 160, 166, 0.9);
}

.mood {
  padding: 0.1rem 0.5rem;
  border: 1px solid var(--color-border);
  border-radius: 999px;
}

.item__text {
  margin: 0;
  font-size: 0.9375rem;
  line-height: 1.75;
  white-space: pre-wrap;
  word-break: break-word;
}

.item__actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.8rem;
  white-space: nowrap;
}

.link {
  padding: 0;
  border: none;
  background: none;
  font-size: 0.8125rem;
  color: var(--color-accent);
  cursor: pointer;
}

.link:hover {
  text-decoration: underline;
  text-underline-offset: 3px;
}

.link:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.link--danger {
  color: #f7768e;
}

.pager {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 1rem;
  margin-top: 2rem;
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

.alert {
  margin: 0 0 1rem;
  padding: 0.6rem 0.8rem;
  border: 1px solid rgba(247, 118, 142, 0.5);
  border-radius: 0.375rem;
  font-size: 0.8125rem;
  color: #f7768e;
}

.ok {
  margin: 0 0 1rem;
  font-size: 0.8125rem;
  color: #9ece6a;
}
</style>
