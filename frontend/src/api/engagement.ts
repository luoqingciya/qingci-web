import { http } from './client'
import type { Paged } from './types/common'

export interface PublicComment {
  id: number
  nickname: string
  body: string
  created_at: string
}
export interface ModerationItem extends PublicComment {
  email: string | null
  post_id: number
  title: string
  slug: string
  visible: boolean
}

export type CommentStatus = 0 | 1 | 2
const admin = '/blog/admin/comments'
const filter = '/blog/admin/comment-filter'

export const fetchComments = (id: number, page: number, signal: AbortSignal) =>
  http.get<Paged<PublicComment>>('/blog/posts/' + id + '/comments', { params: { page, page_size: 10 }, signal })
export const sendComment = (data: { post_id: number; nickname: string; email: string; body: string; website: string }) =>
  http.post('/blog/comments', data)
export const fetchQueue = (status: CommentStatus, page: number, signal: AbortSignal) =>
  http.get<Paged<ModerationItem>>(admin, { params: { status, page, page_size: 10 }, signal })
export const moderate = (id: number, previous: CommentStatus, status: 1 | 2) =>
  http.patch(admin + '/' + id, { previous, status })
export const deleteComment = (id: number) => http.delete(admin + '/' + id)
export const getFilter = () => http.get<{ words: string[] }>(filter)
export const saveFilter = (words: string[]) => http.put<{ words: string[] }>(filter, { words })

export interface ViewStats {
  days: { date: string; views: number; visitors: number; articles: number }[]
  pages: { page: string; views: number }[]
  posts: { id: number; slug: string; title: string; views: number }[]
}
export const fetchStats = (days: number, signal: AbortSignal) =>
  http.get<ViewStats>('/analytics/summary', { params: { days }, signal })

const pages = new Set(['home', 'about', 'portal', 'cube', 'blog', 'blog-archive', 'blog-search', 'share'])

// 文章由详情接口记录。不上报用户输入、搜索词、私密链接或后台路由。
export function recordPage(name: unknown) {
  const page = name === 'share-moment' ? 'share' : name === 'blog-archive-year' ? 'blog-archive' : String(name)
  if (pages.has(page)) void http.post('/analytics/views', { page }).catch(() => {})
}
