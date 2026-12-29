import type { PostBrief } from './blog'
import type { ListQuery } from './common'
import type { Share } from './share'

/** 待办状态，与规划书 5.5 的数值语义一致。 */
export const TODO_STATUS = {
  PENDING: 0,
  DONE: 1,
  ARCHIVED: 2,
} as const

export interface Todo {
  id: number
  title: string
  description: string | null
  due_at: string | null
  priority: number
  status: number
  overdue: boolean
  created_at: string | null
  updated_at: string | null
}

export interface TodoWritePayload {
  title?: string
  description?: string | null
  due_at?: string | null
  priority?: number
}

export interface Note {
  id: number
  content: string
  tags: string[]
  created_at: string | null
  updated_at: string | null
}

export interface NoteWritePayload {
  content?: string
  tags?: string[] | null
}

export interface DashboardTodoStats {
  pending: number
  due_today: number
  overdue: number
}

export interface Dashboard {
  recent_posts: PostBrief[]
  recent_shares: Share[]
  todos: DashboardTodoStats
  notes_count: number
  drafts_count: number
  /** 待评判答卷数（规划书 10.4 的红点）。实时统计，不是缓存值。 */
  pending_reviews: number
  review_groups: { exam_id: number; title: string; count: number }[]
  due_tasks: Todo[]
  /** 本次团聚数据的服务端时刻。每次请求都重新计算，故它就是「统计截至时间」。 */
  generated_at: string | null
}

export interface TodoListQuery extends ListQuery {
  due?: 'today' | 'overdue'
  tz_offset_minutes?: number
}

export interface AIStatus {
  enabled: boolean
}

export interface AIParsedTodo {
  title: string
  description: string | null
  due_at: string | null
  priority: number
}
