<script setup lang="ts">
/** 后台文章列表：含草稿，可发布/转草稿/删除。 */
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'

import { deletePost, fetchAdminPosts, setPostStatus } from '../../api/blog'
import { ApiError } from '../../api/client'
import { POST_STATUS, type PostBrief } from '../../api/types'
import ContentPage from '../../components/ContentPage.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { formatDateTime } from '../../utils/format'
import { areaPath } from '../../utils/nav'

const route = useRoute()
const router = useRouter()

const posts = ref<PostBrief[]>([])
const total = ref(0)
const loading = ref(true)
const error = ref<string | null>(null)
const unauthenticated = ref(false)
const busyId = ref<number | null>(null)

const statusFilter = computed(() => {
  const raw = route.query.status
  return raw === undefined || raw === '' ? null : Number(raw)
})

function editPath(id: number): string {
  return areaPath('admin', `/posts/${id}`)
}

function publicPath(slug: string): string {
  return areaPath('blog', `/${slug}`)
}

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  unauthenticated.value = false
  try {
    const query = statusFilter.value === null ? {} : { status: statusFilter.value }
    const data = await fetchAdminPosts({ ...query, page_size: 50, sort_by: 'updated_at' })
    posts.value = data.items
    total.value = data.total
  } catch (err) {
    if (err instanceof ApiError && err.code === 20000) {
      unauthenticated.value = true
    } else {
      error.value = err instanceof Error ? err.message : '加载失败'
    }
  } finally {
    loading.value = false
  }
}

function setFilter(status: number | null): void {
  void router.push({ query: status === null ? {} : { status } })
}

async function toggleStatus(post: PostBrief): Promise<void> {
  busyId.value = post.id
  try {
    const next =
      post.status === POST_STATUS.PUBLISHED ? POST_STATUS.DRAFT : POST_STATUS.PUBLISHED
    await setPostStatus(post.id, next)
    await load()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '操作失败'
  } finally {
    busyId.value = null
  }
}

async function remove(post: PostBrief): Promise<void> {
  if (!window.confirm(`确定删除《${post.title}》？该操作不可撤销。`)) return
  busyId.value = post.id
  try {
    await deletePost(post.id)
    await load()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '删除失败'
  } finally {
    busyId.value = null
  }
}

onMounted(() => {
  setPageMeta({ title: '文章管理' })
  void load()
})

watch(() => route.query.status, load)
</script>

<template>
  <ContentPage area="admin">
    <div class="head">
      <h1 class="title">文章管理</h1>
      <div class="head__actions">
        <RouterLink class="ghost" :to="areaPath('admin', '/shares')">
          动态管理
        </RouterLink>
        <RouterLink class="ghost" :to="areaPath('admin', '/security')">
          安全设置
        </RouterLink>
        <RouterLink class="ghost" :to="areaPath('admin', '/shares/new')">
          发动态
        </RouterLink>
        <RouterLink class="primary" :to="areaPath('admin', '/posts/new')">
          写文章
        </RouterLink>
      </div>
    </div>

    <div class="filters">
      <button
        class="chip"
        :class="{ 'is-active': statusFilter === null }"
        type="button"
        @click="setFilter(null)"
      >
        全部
      </button>
      <button
        class="chip"
        :class="{ 'is-active': statusFilter === POST_STATUS.DRAFT }"
        type="button"
        @click="setFilter(POST_STATUS.DRAFT)"
      >
        草稿
      </button>
      <button
        class="chip"
        :class="{ 'is-active': statusFilter === POST_STATUS.PUBLISHED }"
        type="button"
        @click="setFilter(POST_STATUS.PUBLISHED)"
      >
        已发布
      </button>
    </div>

    <p v-if="loading" class="hint">加载中…</p>
    <p v-else-if="unauthenticated" class="hint hint--error">
      未登录或会话已过期，请先登录后台。
    </p>
    <p v-else-if="error" class="hint hint--error">{{ error }}</p>
    <p v-else-if="!posts.length" class="hint">还没有文章，点右上角开始写。</p>

    <table v-else class="table">
      <thead>
        <tr>
          <th>标题</th>
          <th>状态</th>
          <th>更新时间</th>
          <th>操作</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="post in posts" :key="post.id">
          <td>
            <RouterLink class="table__title" :to="editPath(post.id)">
              {{ post.title }}
            </RouterLink>
            <span class="table__slug">{{ post.slug }}</span>
          </td>
          <td>
            <span class="badge" :class="post.status === POST_STATUS.PUBLISHED ? 'badge--on' : ''">
              {{ post.status === POST_STATUS.PUBLISHED ? '已发布' : '草稿' }}
            </span>
          </td>
          <td class="table__time">{{ formatDateTime(post.updated_at) }}</td>
          <td class="table__actions">
            <button
              class="link"
              type="button"
              :disabled="busyId === post.id"
              @click="toggleStatus(post)"
            >
              {{ post.status === POST_STATUS.PUBLISHED ? '转草稿' : '发布' }}
            </button>
            <a
              v-if="post.status === POST_STATUS.PUBLISHED"
              class="link"
              :href="publicPath(post.slug)"
              target="_blank"
              rel="noopener noreferrer"
            >
              查看
            </a>
            <button
              class="link link--danger"
              type="button"
              :disabled="busyId === post.id"
              @click="remove(post)"
            >
              删除
            </button>
          </td>
        </tr>
      </tbody>
    </table>

    <p v-if="!loading && posts.length" class="total">共 {{ total }} 篇</p>
  </ContentPage>
</template>

<style scoped>
.head {
  display: flex;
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
  align-items: center;
  gap: 0.75rem;
}

.ghost {
  padding: 0.4rem 0.9rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  font-size: 0.875rem;
  color: var(--color-text-muted);
}

.ghost:hover {
  color: var(--color-text);
}

.primary {
  padding: 0.4rem 1rem;
  border: 1px solid var(--color-accent);
  border-radius: 0.375rem;
  font-size: 0.875rem;
  color: var(--color-accent);
}

.primary:hover {
  background: rgba(122, 162, 247, 0.12);
}

.filters {
  display: flex;
  gap: 0.5rem;
  margin-bottom: 1.25rem;
}

.chip {
  padding: 0.3rem 0.8rem;
  border: 1px solid var(--color-border);
  border-radius: 999px;
  background: transparent;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
  cursor: pointer;
}

.chip.is-active {
  border-color: var(--color-accent);
  color: var(--color-accent);
}

.hint {
  color: var(--color-text-muted);
}

.hint--error {
  color: #f7768e;
}

.table {
  width: 100%;
  border-collapse: collapse;
  font-size: 0.875rem;
}

.table th {
  padding: 0.5rem 0.5rem;
  border-bottom: 1px solid var(--color-border);
  font-weight: 500;
  text-align: left;
  color: var(--color-text-muted);
}

.table td {
  padding: 0.75rem 0.5rem;
  border-bottom: 1px solid rgba(255, 255, 255, 0.06);
  vertical-align: top;
}

.table__title {
  color: var(--color-text);
}

.table__title:hover {
  color: var(--color-accent);
}

.table__slug {
  display: block;
  margin-top: 0.2rem;
  font-size: 0.75rem;
  color: rgba(154, 160, 166, 0.7);
}

.table__time {
  white-space: nowrap;
  color: var(--color-text-muted);
  font-variant-numeric: tabular-nums;
}

.table__actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.6rem;
  white-space: nowrap;
}

.badge {
  display: inline-block;
  padding: 0.1rem 0.5rem;
  border: 1px solid var(--color-border);
  border-radius: 999px;
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.badge--on {
  border-color: rgba(122, 162, 247, 0.6);
  color: var(--color-accent);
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

.total {
  margin-top: 1rem;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}
</style>
