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

/**
 * 后台分类 / 标签列表行。
 *
 * 比公开列表多一个 `post_count`——管理页要显示「被几篇文章使用」，
 * 删除前用户得知道这一删会牵动多少内容。
 */
export interface TaxonomyRow {
  id: number
  name: string
  slug: string
  post_count: number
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

/** 相邻文章的跳转信息（上一篇 / 下一篇）。 */
export interface PostNeighbor {
  slug: string
  title: string
}

export interface PostDetail extends PostBrief {
  content: string
  /** 阅读数：含本次访问（公开详情原子自增；草稿与后台预览不计数） */
  views: number
  /** 列表里上面那篇（更新）；已是最新时为 null */
  prev: PostNeighbor | null
  /** 列表里下面那篇（更旧）；已是最旧时为 null */
  next: PostNeighbor | null
  /** 相关文章（按共同标签推荐），最多 3 条 */
  related: PostNeighbor[]
}

export interface ArchiveYear {
  year: number
  total: number
}

/** 归档分组里的一篇文章。只带归档页用得到的字段（不含摘要/封面/分类标签）。 */
export interface ArchivePost {
  slug: string
  title: string
  published_at: string
}

/** 归档页用：某一年及其全部文章（`/archive/all` 一次返回所有年份）。 */
export interface ArchiveGroup extends ArchiveYear {
  posts: ArchivePost[]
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
