export type SearchKind = 'all' | 'post' | 'question' | 'share'

/** 检索结果类型（与后端 `groups[].type` 对应）。 */
export type SearchGroupType = 'post' | 'question' | 'share'

export interface SearchHit {
  id: string
  title: string
  /** 高亮片段，含 `<em>` 标记；渲染前必须净化 */
  snippet: string
  slug: string | null
  tags: string[]
  category_name: string
  published_at: string | null
  exam_id: number | null
  exam_title: string | null
  order_no: number | null
  type: number | null
  type_label: string | null
  stem: string | null
  score: number | null
  created_at: string | null
  mood: string | null
}

export interface SearchGroup {
  type: SearchGroupType
  label: string
  total: number
  items: SearchHit[]
}

export interface SearchResult {
  query: string
  kind: SearchKind
  limit?: number
  offset?: number
  total: number
  groups: SearchGroup[]
  /** true = 全文引擎不可用，后端用标题/摘要/正文的 LIKE 兜底（结果不完整） */
  degraded: boolean
}
