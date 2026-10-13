/** 博客 API（规划书第八章）。公开接口与后台接口都在这里。 */
import { http } from './client'
import type {
  ArchiveYear,
  Category,
  ListQuery,
  Paged,
  PostBrief,
  PostDetail,
  PostWritePayload,
  Tag,
} from './types'

/** 过滤掉空值，避免把 `category=` 这类空参数发给后端。 */
function toParams(query: ListQuery): Record<string, unknown> {
  return Object.fromEntries(
    Object.entries(query).filter(
      ([, value]) => value !== undefined && value !== null && value !== '',
    ),
  )
}

// ---------------- 公开 ----------------

export function fetchPosts(query: ListQuery = {}): Promise<Paged<PostBrief>> {
  return http.get<Paged<PostBrief>>('/blog/posts', { params: toParams(query) })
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

export function fetchArchiveYear(year: number): Promise<PostBrief[]> {
  return http.get<PostBrief[]>(`/blog/archive/${year}`)
}

// ---------------- 后台 ----------------

export function fetchAdminPosts(query: ListQuery = {}): Promise<Paged<PostBrief>> {
  return http.get<Paged<PostBrief>>('/blog/admin/posts', { params: toParams(query) })
}

export function fetchAdminPost(id: number): Promise<PostDetail> {
  return http.get<PostDetail>(`/blog/admin/posts/${id}`)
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
