/** 与后端统一响应格式对应的类型定义。 */

export interface SocialLink {
  name: string
  url: string
}

/** 站点配置公开视图（对应 GET /api/home/config 的 data）。 */
export interface SiteConfig {
  site_name: string
  tagline: string | null
  hero_images: string[]
  footer_text: string | null
  social_links: SocialLink[]
  icp_enabled: boolean
  icp_number: string | null
  icp_link: string | null
  police_enabled: boolean
  police_number: string | null
  police_link: string | null
  police_icon: string | null
  updated_at: string | null
}

/** 关于页内容（对应 GET /api/home/about 的 data）。 */
export interface AboutContent {
  about_content: string
  updated_at: string | null
}

/** 站点配置的可更新字段。 */
export type SiteConfigUpdate = Partial<Omit<SiteConfig, 'updated_at'>>

// ---------------- 博客 ----------------

/** 文章状态，与后端规划书 5.3 的数值语义一致。 */
export const POST_STATUS = {
  DRAFT: 0,
  PUBLISHED: 1,
} as const

export interface Category {
  id: number
  name: string
  slug: string
}

export interface Tag {
  id: number
  name: string
  slug: string
}

export interface PostBrief {
  id: number
  title: string
  slug: string
  summary: string | null
  cover: string | null
  category: Category | null
  tags: Tag[]
  status: number
  published_at: string | null
  created_at: string | null
  updated_at: string | null
}

export interface PostDetail extends PostBrief {
  content: string
}

export interface ArchiveYear {
  year: number
  total: number
}

/** 后端统一的分页响应体。 */
export interface Paged<T> {
  items: T[]
  total: number
  page: number
  page_size: number
}

/** 文章写入负载（创建与部分更新共用）。 */
export interface PostWritePayload {
  title?: string
  slug?: string | null
  summary?: string | null
  content?: string
  cover?: string | null
  category_id?: number | null
  tag_ids?: number[]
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
