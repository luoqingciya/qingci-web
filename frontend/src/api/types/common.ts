/** 后端统一的分页响应体。 */
export interface Paged<T> {
  items: T[]
  total: number
  page: number
  page_size: number
}

export interface UploadResult {
  url: string
  thumb_url: string | null
  size: number
  mime: string
}

export interface ListQuery {
  page?: number
  page_size?: number
  keyword?: string
  sort_by?: string
  order?: 'asc' | 'desc'
  category?: string
  tag?: string
  status?: number
}
