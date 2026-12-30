/** 博客 API（规划书第八章）。公开接口与后台接口都在这里。 */
import { http, toParams } from './client'
import type { ListQuery, Paged } from './types/common'
import type {
  ArchiveGroup,
  ArchiveYear,
  Category,
  PostBrief,
  PostDetail,
  PostWritePayload,
  Tag,
  TaxonomyRow,
} from './types/blog'

// ---------------- 公开 ----------------

export function fetchPosts(query: ListQuery = {}, signal?: AbortSignal): Promise<Paged<PostBrief>> {
  return http.get<Paged<PostBrief>>('/blog/posts', { params: toParams(query), signal })
}

export function fetchPost(slug: string): Promise<PostDetail> {
  return http.get<PostDetail>(`/blog/posts/${encodeURIComponent(slug)}`)
}

export function fetchCategories(): Promise<Category[]> {
  return http.get<Category[]>('/blog/categories')
}

export function fetchTags(): Promise<Tag[]> {
  return http.get<Tag[]>('/blog/tags')
}

export function fetchArchive(): Promise<ArchiveYear[]> {
  return http.get<ArchiveYear[]>('/blog/archive')
}

/** 归档页用：一次拿到按年份分组的全部文章（避免逐年发请求）。 */
export function fetchArchiveGrouped(): Promise<ArchiveGroup[]> {
  return http.get<ArchiveGroup[]>('/blog/archive/all')
}

export function fetchArchiveYear(year: number): Promise<PostBrief[]> {
  return http.get<PostBrief[]>(`/blog/archive/${year}`)
}

// ---------------- 后台 ----------------

export function fetchAdminPosts(query: ListQuery = {}, signal?: AbortSignal): Promise<Paged<PostBrief>> {
  return http.get<Paged<PostBrief>>('/blog/admin/posts', { signal, params: toParams(query) })
}

export function fetchAdminPost(id: number, signal?: AbortSignal): Promise<PostDetail> {
  return http.get<PostDetail>(`/blog/admin/posts/${id}`, { signal })
}

export function createPost(payload: PostWritePayload): Promise<PostDetail> {
  return http.post<PostDetail>('/blog/admin/posts', payload)
}

export function updatePost(
  id: number,
  payload: PostWritePayload,
): Promise<PostDetail> {
  return http.patch<PostDetail>(`/blog/admin/posts/${id}`, payload)
}

export function setPostStatus(
  id: number,
  status: number,
  autoShare = false,
  publishedAt?: string | null,
): Promise<PostDetail> {
  return http.post<PostDetail>(`/blog/admin/posts/${id}/publish`, {
    status,
    auto_share: autoShare,
    // 传未来时间即「定时发布」：到点自动对外可见，不需要调度器
    published_at: publishedAt ?? null,
  })
}

export function deletePost(id: number): Promise<null> {
  return http.delete<null>(`/blog/admin/posts/${id}`)
}

export function createCategory(payload: {
  name: string
  slug?: string
}): Promise<Category> {
  return http.post<Category>('/blog/admin/categories', payload)
}

export function createTag(payload: { name: string; slug?: string }): Promise<Tag> {
  return http.post<Tag>('/blog/admin/tags', payload)
}

// ---------------- 分类 / 标签治理（改名、删除、合并） ----------------
//
// 创建接口是**幂等**的：同名（忽略大小写）会返回已有项而不是新建一个。

export function fetchAdminCategories(): Promise<TaxonomyRow[]> {
  return http.get<TaxonomyRow[]>('/blog/admin/categories')
}

export function fetchAdminTags(): Promise<TaxonomyRow[]> {
  return http.get<TaxonomyRow[]>('/blog/admin/tags')
}

export function updateCategory(
  id: number,
  payload: { name?: string; slug?: string },
): Promise<Category> {
  return http.patch<Category>(`/blog/admin/categories/${id}`, payload)
}

export function updateTag(
  id: number,
  payload: { name?: string; slug?: string },
): Promise<Tag> {
  return http.patch<Tag>(`/blog/admin/tags/${id}`, payload)
}

/**
 * 删除分类 / 标签。
 *
 * `force=false` 时，若仍被文章使用，后端返回 409 并带上数量——前端据此弹确认，
 * 用户同意后再用 `force=true` 重试。这是为了避免一次误点清掉几十篇文章的标签。
 */
export function deleteCategory(id: number, force = false): Promise<null> {
  return http.delete<null>(`/blog/admin/categories/${id}${force ? '?force=true' : ''}`)
}

export function deleteTag(id: number, force = false): Promise<null> {
  return http.delete<null>(`/blog/admin/tags/${id}${force ? '?force=true' : ''}`)
}

/** 把 `id` 标签并入 `targetId`，源标签随后被删除。 */
export function mergeTag(id: number, targetId: number): Promise<Tag> {
  return http.post<Tag>(`/blog/admin/tags/${id}/merge`, { target_id: targetId })
}

/** 把一条分享转成博客草稿（规划书 9.7）。端点属博客模块。 */
export function createPostFromShare(payload: {
  share_id: number
  title: string
  slug?: string | null
  category_id?: number | null
  tag_ids?: number[]
}): Promise<PostDetail> {
  return http.post<PostDetail>('/blog/admin/posts/from-share', payload)
}

export interface PostRevision {
  id: number
  title: string
  created_at: string
}
export function fetchRevisions(id: number): Promise<PostRevision[]> {
  return http.get('/blog/admin/posts/' + id + '/revisions')
}
export function fetchRevision(id: number, version: number): Promise<PostDetail> {
  return http.get('/blog/admin/posts/' + id + '/revisions/' + version)
}
