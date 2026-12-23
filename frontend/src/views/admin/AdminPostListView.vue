<script setup lang="ts">
import AdminListTools from '../../components/AdminListTools.vue'
import { useAdminPreference } from '../../composables/useAdminPreference'

import FilterBar from '../../components/FilterBar.vue'
import PageHeader from '../../components/PageHeader.vue'
/** 后台文章列表：含草稿，可发布/转草稿/删除。 */
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'

import { deletePost, fetchAdminPosts, setPostStatus } from '../../api/blog'
import { ApiError } from '../../api/client'
import { POST_STATUS, type PostBrief } from '../../api/types'
import ContentPage from '../../components/ContentPage.vue'
import PageState from '../../components/PageState.vue'
import Pagination from '../../components/Pagination.vue'
import AdminNav from '../../components/AdminNav.vue'
import { useDialog } from '../../composables/useDialog'
import { useDelayedDelete } from '../../composables/useDelayedDelete'
import { setPageMeta } from '../../composables/usePageMeta'
import { useToast } from '../../composables/useToast'
import { formatDateTime } from '../../utils/format'
import { areaPath, areaUrl } from '../../utils/nav'

const route = useRoute()
const router = useRouter()

const dialog = useDialog()
const toast = useToast()

// 删除走「延迟提交 + 撤销」，load() 需用 isPending 过滤（见 composable 说明）
const { isPending, scheduleDelete } = useDelayedDelete(deletePost)

const posts = ref<PostBrief[]>([])
const total = ref(0)
const loading = ref(true)
const togglingIds = ref<Set<number>>(new Set())
const error = ref<string | null>(null)
const unauthenticated = ref(false)

/** 每页条数：原先固定 50 且没有分页，第 51 篇之后在列表里**无法到达**。 */
const PAGE_SIZE = 20

const statusFilter = computed(() => {
  const raw = route.query.status
  return raw === undefined || raw === '' ? null : Number(raw)
})

const page = computed(() => Math.max(1, Number(route.query.page ?? 1) || 1))
const keywordQuery = computed(() => String(route.query.keyword ?? '').trim())
const totalPages = computed(() => Math.max(1, Math.ceil(total.value / PAGE_SIZE)))

/** 搜索框本地值：提交后才写入 URL，避免每敲一个字都请求一次。 */
const keyword = ref(keywordQuery.value)

function editPath(id: number): string {
  return areaPath('admin', `/posts/${id}`)
}

/**
 * 前台文章地址。
 *
 * 必须是**跨子域绝对地址**：admin. 与 blog. 是两个子域，用相对路径
 * `/slug` 会在 admin. 上打开 `https://admin.域名/<slug>`，命中 404 白屏。
 */
function publicPath(slug: string): string {
  return areaUrl('blog', `/${slug}`)
}

/** 已发布但发布时间还没到：由定时任务在到点后切成真正可见。 */
function isScheduled(post: PostBrief): boolean {
  if (post.status !== POST_STATUS.PUBLISHED || !post.published_at) return false
  return new Date(post.published_at).getTime() > Date.now()
}

let requestId = 0
async function load(options: { silent?: boolean } = {}): Promise<void> {
  const request = ++requestId
  const silent = options.silent ?? false
  if (!silent && posts.value.length === 0) {
    loading.value = true
  }
  error.value = null
  unauthenticated.value = false
  try {
    const query = statusFilter.value === null ? {} : { status: statusFilter.value }
    const data = await fetchAdminPosts({
      ...query,
      page: page.value,
      page_size: PAGE_SIZE,
      sort_by: sort.value === '最近更新' ? 'updated_at' : sort.value === '标题升序' ? 'title' : 'created_at',
      order: sort.value === '最近更新' ? 'desc' : 'asc',
      // 后端 PageDep 支持 keyword，走的是文章标题/正文模糊匹配
      ...(keywordQuery.value ? { keyword: keywordQuery.value } : {}),
    })
    if (request !== requestId) return
    posts.value = data.items.filter((item) => !isPending(item.id))
    total.value = data.total
  } catch (err) {
    if (request !== requestId) return
    if (err instanceof ApiError && err.code === 20000) {
      unauthenticated.value = true
    } else {
      const msg = err instanceof Error ? err.message : '加载失败'
      if (posts.value.length > 0) {
        toast.error(msg)
      } else {
        error.value = msg
      }
    }
  } finally {
    if (request === requestId) loading.value = false
  }
}

function setFilter(status: number | null): void {
  // 换筛选条件时回到第 1 页：否则会停在一个新条件下不存在的页码上，显示空白
  void router.push({
    query: {
      ...(status === null ? {} : { status }),
      ...(keywordQuery.value ? { keyword: keywordQuery.value } : {}),
    },
  })
}

function search(): void {
  const text = keyword.value.trim()
  void router.push({
    query: {
      ...(statusFilter.value === null ? {} : { status: statusFilter.value }),
      ...(text ? { keyword: text } : {}),
    },
  })
}

function goToPage(next: number): void {
  void router.push({
    query: {
      ...(statusFilter.value === null ? {} : { status: statusFilter.value }),
      ...(keywordQuery.value ? { keyword: keywordQuery.value } : {}),
      page: next,
    },
  })
}

function clearFilters(): void {
  keyword.value = ''
  void router.push({ query: {} })
}

function stepBackIfEmpty(): void {
  if (posts.value.length === 0 && page.value > 1) {
    void router.replace({
      query: {
        ...(statusFilter.value === null ? {} : { status: statusFilter.value }),
        ...(keywordQuery.value ? { keyword: keywordQuery.value } : {}),
        page: page.value - 1,
      },
    })
  }
}

/** 状态变化后的本地同步：仍匹配当前筛选则原地替换，否则移出视图。 */
function applyStatusLocally(next: PostBrief): void {
  const index = posts.value.findIndex((item) => item.id === next.id)
  if (index === -1) return
  if (statusFilter.value === null || statusFilter.value === next.status) {
    posts.value.splice(index, 1, next)
  } else {
    posts.value.splice(index, 1)
    total.value = Math.max(0, total.value - 1)
  }
}

async function toggleStatus(post: PostBrief): Promise<void> {
  if (togglingIds.value.has(post.id)) return
  const nextSet = new Set(togglingIds.value)
  nextSet.add(post.id)
  togglingIds.value = nextSet

  const next =
    post.status === POST_STATUS.PUBLISHED ? POST_STATUS.DRAFT : POST_STATUS.PUBLISHED
  const prevPosts = [...posts.value]
  const prevTotal = total.value
  // 乐观更新：发布/转草稿是单个字段的状态翻转，不需要等一次列表请求
  applyStatusLocally({ ...post, status: next })
  try {
    const updated = await setPostStatus(post.id, next)
    applyStatusLocally({
      ...post,
      status: updated.status,
      published_at: updated.published_at,
      updated_at: updated.updated_at,
    })
    toast.success(updated.status === POST_STATUS.PUBLISHED ? '已发布' : '已转为草稿')
    stepBackIfEmpty()
  } catch (err) {
    // 筛选视图下刚才移出的文章已不在 posts 里，applyStatusLocally(post) 找不到索引会彻底丢掉
    posts.value = prevPosts
    total.value = prevTotal
    toast.error(err instanceof Error ? err.message : '操作失败')
  } finally {
    const after = new Set(togglingIds.value)
    after.delete(post.id)
    togglingIds.value = after
  }
}

async function remove(post: PostBrief): Promise<void> {
  if (
      !(await dialog.confirm({
        title: `确定删除《${post.title}》？`,
        message: '删除后 6 秒内可以撤销。',
        tone: 'danger',
        confirmText: '删除',
      }))
    )
      return
  const index = posts.value.findIndex((item) => item.id === post.id)
  if (index === -1) return
  posts.value.splice(index, 1)
  total.value = Math.max(0, total.value - 1)

  scheduleDelete(post.id, {
    label: `已删除《${post.title}》`,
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

onMounted(() => {
  setPageMeta({ title: '文章管理' })
  void load()
})

// 筛选、搜索、翻页都体现在 URL 上，前进/后退与刷新都能还原
watch(() => route.query, () => {
  selected.value = []
  keyword.value = keywordQuery.value
  void load()
})

const selected = ref<number[]>([])
const hidden = useAdminPreference<string[]>('posts-hidden', [])
const sort = useAdminPreference('posts-sort', '最近更新')
watch(sort, () => { selected.value = []; void load() })
function batchAction(id: number, action: string) {
  const status = action === '发布' ? POST_STATUS.PUBLISHED : POST_STATUS.DRAFT
  if (posts.value.find(p => p.id === id)?.status === status) return Promise.resolve()
  return setPostStatus(id, status)
}
</script>

<template>
  <ContentPage area="admin" :data-list-ready="!loading">
    <AdminNav />

    <PageHeader title="文章管理">
      <RouterLink class="button button--primary" :to="areaPath('admin', '/posts/new')">
        写文章
      </RouterLink>
    </PageHeader>

    <FilterBar v-model="keyword" label="搜索文章" placeholder="标题或正文"
      :filtered="!!keyword || statusFilter !== null" :total="loading ? undefined : total"
      @search="search" @clear="clearFilters">
      <div class="filters">
        <button
          class="chip"
          :class="{ 'is-active': statusFilter === null }"
          type="button"
          :aria-pressed="statusFilter === null"
          @click="setFilter(null)"
        >
          全部
        </button>
        <button
          class="chip"
          :class="{ 'is-active': statusFilter === POST_STATUS.DRAFT }"
          type="button"
          :aria-pressed="statusFilter === POST_STATUS.DRAFT"
          @click="setFilter(POST_STATUS.DRAFT)"
        >
          草稿
        </button>
        <button
          class="chip"
          :class="{ 'is-active': statusFilter === POST_STATUS.PUBLISHED }"
          type="button"
          :aria-pressed="statusFilter === POST_STATUS.PUBLISHED"
          @click="setFilter(POST_STATUS.PUBLISHED)"
        >
          已发布
        </button>
      </div>

    </FilterBar>

    <AdminListTools v-model:sort="sort" v-model:hidden="hidden" v-model:selected="selected"
      :ids="posts.map(i => i.id)" :sorts="['最近更新', '最早创建', '标题升序']" :columns="['状态', '更新时间']"
      :actions="['发布', '转草稿']" :apply="batchAction" @reload="load()" />
    <PageState v-if="loading" kind="loading" title="正在加载文章列表" />
    <PageState
      v-else-if="unauthenticated"
      kind="error"
      title="未登录或会话已过期"
      description="请先登录后台后再查看文章列表。"
    />
    <PageState
      v-else-if="error"
      kind="error"
      title="文章列表加载失败"
      :description="error"
      action-label="重试"
      @action="load"
    />

    <div v-else-if="posts.length" class="table-wrap">
      <table class="table">
        <thead>
          <tr>
            <th>标题</th>
            <th v-if="!hidden.includes('状态')" class="col-status">状态</th>
            <th v-if="!hidden.includes('更新时间')" class="col-time">更新时间</th>
            <th class="col-actions">操作</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="post in posts" :key="post.id">
            <td>
                <input v-model="selected" class="row-check" type="checkbox" :value="post.id" :aria-label="'选择' + post.title" />
              <RouterLink class="table__title" :to="editPath(post.id)">
                {{ post.title }}
              </RouterLink>
              <span class="table__slug">{{ post.slug }}</span>
            </td>
            <td v-if="!hidden.includes('状态')" class="col-status">
              <span class="badge" :class="post.status === POST_STATUS.PUBLISHED ? 'badge--on' : ''">
                {{ post.status === POST_STATUS.PUBLISHED ? '已发布' : '草稿' }}
              </span>
              <span v-if="isScheduled(post)" class="badge badge--warn" :title="formatDateTime(post.published_at)">
                定时发布
              </span>
            </td>
            <td v-if="!hidden.includes('更新时间')" class="col-time table__time">{{ formatDateTime(post.updated_at) }}</td>
            <td class="col-actions table__actions">
              <button
                class="link"
                type="button"
                :disabled="togglingIds.has(post.id)"
                @click="toggleStatus(post)"
              >
                {{ post.status === POST_STATUS.PUBLISHED ? '转草稿' : '发布' }}
              </button>
              <a
                v-if="post.status === POST_STATUS.PUBLISHED && !isScheduled(post)"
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
                
                @click="remove(post)"
              >
                删除
              </button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>

    <PageState
      v-if="!loading && !error && !unauthenticated && !posts.length"
      kind="empty"
      :title="keywordQuery ? `没有匹配「${keywordQuery}」的文章` : '还没有文章'"
      :description="keywordQuery ? '换个关键词试试，或清除筛选条件。' : '点右上角「写文章」开始创作。'"
      :action-label="keywordQuery || statusFilter !== null ? '清除筛选' : undefined"
      @action="clearFilters"
    />

    <Pagination
      :page="page"
      :total-pages="totalPages"
      @change="goToPage"
    />
  </ContentPage>
</template>

<style scoped>
.filters {
  display: flex;
  gap: 0.4rem;
  flex-shrink: 0;
}

.chip {
  padding: 0.3rem 0.8rem;
  font-size: var(--text-sm);
}

/* 表格的卡片容器与内边距由全局基础组件层的 `.table-wrap` 提供（多个后台页共用）；
   这里只保留本页特有的列宽与单元格排布。 */
.table {
  width: 100%;
  border-collapse: collapse;
  font-size: var(--text-base);
  background: transparent;
}

.table th {
  padding: 0.6rem 0.9rem;
  border-bottom: 1px solid var(--color-border);
  font-size: var(--text-xs);
  font-weight: 500;
  letter-spacing: 0.02em;
  color: var(--color-text-dim);
}

.table td {
  padding: 0.65rem 0.9rem;
  vertical-align: middle;
  border-bottom: 1px solid var(--color-border-soft);
}

.table tbody tr:last-child td {
  border-bottom: none;
}

.table tbody tr:hover {
  background: rgba(255, 255, 255, 0.02);
}

.col-status {
  width: 6rem;
}

.col-time {
  width: 11rem;
}

.col-actions {
  width: 12rem;
  text-align: right;
}

.table__title {
  color: var(--color-text);
  font-weight: 500;
}

.table__title:hover {
  color: var(--color-accent);
}

.table__slug {
  display: block;
  margin-top: 0.15rem;
  font-family: var(--font-mono);
  font-size: 0.6875rem;
  color: var(--color-text-dim);
}

.table__time {
  white-space: nowrap;
  font-size: var(--text-sm);
  color: var(--color-text-muted);
  font-variant-numeric: tabular-nums;
}

/* ⚠️ 不要用 `display: flex`。
   这个类是加在 `<td>` 上的，一旦改成 flex，它就不再是 `table-cell`，
   表格布局不会把它拉伸到行高——它的下边框就比同行其它单元格高出一截
   （实测差 27px，看起来就是「底下那条分割线没对齐」）。
   按钮之间的间距改用相邻兄弟的 margin，效果与 gap 一致。 */
.table__actions {
  white-space: nowrap;
}

.table__actions > * + * {
  margin-left: 0.25rem;
}

.badge {
  padding: 0.1rem 0.5rem;
  font-size: var(--text-xs);
}

@media (max-width: 70rem) {
  /* 表格在手机上无法保持可读：4 列挤进 390px 后标题列只剩 60px，
     每行只能放两三个字，操作列还会被容器裁掉。
     这里把表格**重排成卡片列表**：thead 隐藏，每行变成一张卡，
     单元格依次堆叠。表格语义与键盘顺序都不变，只改呈现。 */
  .table-wrap {
    border: none;
    background: transparent;
    overflow: visible;
  }

  .table thead {
    display: none;
  }

  .table,
  .table tbody,
  .table tr,
  .table td {
    display: block;
    width: auto;
  }

  .table tr {
    margin-bottom: 0.6rem;
    padding: 0.9rem 1rem;
    border: 1px solid var(--color-border);
    border-radius: var(--radius);
    background: var(--color-surface);
  }

  .table td {
    padding: 0;
    border: none;
  }

  .table td + td {
    margin-top: 0.5rem;
  }

  .table td.col-time { font-size:var(--text-xs); }

  .col-actions {
    text-align: left;
  }

  /* 卡片布局下操作链接独占一行，可以给足触控高度 */
  .table__actions .link {
    padding: 0.45rem 0.5rem;
  }

}
</style>
