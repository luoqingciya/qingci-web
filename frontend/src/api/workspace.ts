/** 工作台 API（规划书第十章）：待办、笔记、仪表盘、AI。 */
import { http } from './client'
import type {
  AIParsedTodo,
  AIStatus,
  Dashboard,
  ListQuery,
  Note,
  NoteWritePayload,
  Paged,
  Todo,
  TodoListQuery,
  TodoWritePayload,
} from './types'

function toParams(query: object): Record<string, unknown> {
  return Object.fromEntries(
    Object.entries(query).filter(
      ([, value]) => value !== undefined && value !== null && value !== '',
    ),
  )
}

/** 客户端时区偏移（分钟，JS getTimezoneOffset 语义），用于服务端计算「今日」。 */
export function clientTzOffsetMinutes(): number {
  return new Date().getTimezoneOffset()
}

// ---------------- 仪表盘 ----------------

export function fetchDashboard(): Promise<Dashboard> {
  return http.get<Dashboard>('/ws/dashboard', {
    params: { tz_offset_minutes: clientTzOffsetMinutes() },
  })
}

// ---------------- 待办 ----------------

export function fetchTodos(query: TodoListQuery = {}): Promise<Paged<Todo>> {
  return http.get<Paged<Todo>>('/ws/todos', {
    params: toParams({ tz_offset_minutes: clientTzOffsetMinutes(), ...query }),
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

export function fetchNotes(query: ListQuery = {}): Promise<Paged<Note>> {
  return http.get<Paged<Note>>('/ws/notes', { params: toParams(query) })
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
  return http.post('/ws/ai/parse-todo', { text })
}

export function aiSummarize(
  text: string,
  mode: 'summary' | 'rewrite' = 'summary',
): Promise<{ enabled: boolean; result: string }> {
  return http.post('/ws/ai/summarize', { text, mode })
}
