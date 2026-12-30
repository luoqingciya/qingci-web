/** 聚合搜索 API（规划书第十二章）。 */
import { http } from './client'
import type { SearchKind, SearchResult } from './types/search'

export interface SearchQuery {
  q: string
  type?: SearchKind
  /** 检索题目时必填：考题按考试隔离，不允许跨考试搜 */
  examToken?: string
  limit?: number
  offset?: number
}

export function search({
  q,
  type = 'all',
  examToken,
  limit,
  offset,
}: SearchQuery): Promise<SearchResult> {
  return http.get<SearchResult>('/search', {
    params: {
      q,
      type,
      limit,
      ...(offset ? { offset } : {}),
      ...(examToken ? { exam_token: examToken } : {}),
    },
  })
}

export interface SearchStatus {
  enabled: boolean
  available: boolean
  index_shares?: boolean
  indexes?: Record<string, { numberOfDocuments: number }>
}

export const fetchSearchStatus = (signal?: AbortSignal) => http.get<SearchStatus>('/search/status', { signal })
export const rebuildSearch = () =>
  http.post<{ documents: Record<string, number> }>('/search/rebuild', undefined, { timeout: 120_000 })
