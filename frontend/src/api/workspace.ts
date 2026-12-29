/** 工作台 API（规划书第十章）：待办、笔记、仪表盘、AI。 */
import { http, LONG_TIMEOUT_MS, toParams } from './client'
import type { ListQuery, Paged } from './types/common'
import type {
  AIParsedTodo,
  AIStatus,
  Dashboard,
  Note,
  NoteWritePayload,
  Todo,
  TodoListQuery,
  TodoWritePayload,
} from './types/workspace'

/** 客户端时区偏移（分钟，JS getTimezoneOffset 语义），用于服务端计算「今日」。 */
export function clientTzOffsetMinutes(): number {
  return new Date().getTimezoneOffset()
}

// ---------------- 仪表盘 ----------------

export function fetchDashboard(signal?: AbortSignal): Promise<Dashboard> {
  return http.get<Dashboard>('/ws/dashboard', {
    signal,
    params: { tz_offset_minutes: clientTzOffsetMinutes() },
  })
}

// ---------------- 待办 ----------------

export function fetchTodos(query: TodoListQuery = {}, signal?: AbortSignal): Promise<Paged<Todo>> {
  return http.get<Paged<Todo>>('/ws/todos', {
    signal, params: toParams({ tz_offset_minutes: clientTzOffsetMinutes(), ...query }),
  })
}

export function fetchTodo(id: number): Promise<Todo> {
  return http.get<Todo>(`/ws/todos/${id}`)
}

export function createTodo(payload: TodoWritePayload): Promise<Todo> {
  return http.post<Todo>('/ws/todos', payload)
}

export function updateTodo(id: number, payload: TodoWritePayload): Promise<Todo> {
  return http.patch<Todo>(`/ws/todos/${id}`, payload)
}

export function setTodoStatus(id: number, status: number): Promise<Todo> {
  return http.patch<Todo>(`/ws/todos/${id}/status`, { status })
}

export function deleteTodo(id: number): Promise<null> {
  return http.delete<null>(`/ws/todos/${id}`)
}

// ---------------- 笔记 ----------------

export function fetchNotes(query: ListQuery = {}, signal?: AbortSignal): Promise<Paged<Note>> {
  return http.get<Paged<Note>>('/ws/notes', { signal, params: toParams(query) })
}

export function fetchNote(id: number): Promise<Note> {
  return http.get<Note>(`/ws/notes/${id}`)
}

export function createNote(payload: NoteWritePayload): Promise<Note> {
  return http.post<Note>('/ws/notes', payload)
}

export function updateNote(id: number, payload: NoteWritePayload): Promise<Note> {
  return http.patch<Note>(`/ws/notes/${id}`, payload)
}

export function deleteNote(id: number): Promise<null> {
  return http.delete<null>(`/ws/notes/${id}`)
}

// ---------------- AI ----------------

export function fetchAIStatus(): Promise<AIStatus> {
  return http.get<AIStatus>('/ws/ai/status')
}

export function aiParseTodo(text: string): Promise<{ enabled: boolean; parsed: AIParsedTodo }> {
  // AI 上游最长 30 秒（后端 AI_TIMEOUT），前端必须给足余量
  return http.post('/ws/ai/parse-todo', { text }, { timeout: LONG_TIMEOUT_MS })
}

export function aiSummarize(
  text: string,
  mode: 'summary' | 'rewrite' = 'summary',
  options: { signal?: AbortSignal } = {},
): Promise<{ enabled: boolean; result: string }> {
  return http.post(
    '/ws/ai/summarize',
    { text, mode },
    { timeout: LONG_TIMEOUT_MS, signal: options.signal },
  )
}

// ---------------- 数据库自我规整 ----------------

export interface MaintenanceRunSummary {
  skipped: boolean
  reason?: string
  trigger?: string
  ran_at?: string
  expired_sessions?: number
  expired_pending_tokens?: number
  expired_passkey_challenges?: number
  purged_snapshots?: number
  purged_snapshot_files?: number
  purged_orphan_files?: number
  analyzed_tables?: number
}

export interface MaintenanceStatus {
  enabled: boolean
  interval_hours: number
  table_count: number
  total_rows: number
  data_bytes: number
  index_bytes: number
  free_bytes: number
  last_run: MaintenanceRunSummary | null
}

export function fetchMaintenanceStatus(): Promise<MaintenanceStatus> {
  return http.get<MaintenanceStatus>('/ws/maintenance')
}

export function runMaintenanceNow(): Promise<MaintenanceRunSummary> {
  return http.post<MaintenanceRunSummary>('/ws/maintenance/run', {}, { timeout: LONG_TIMEOUT_MS })
}
