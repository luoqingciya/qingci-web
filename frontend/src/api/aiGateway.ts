import { API_BASE, http } from './client'

export interface Provider {
  id: number; name: string; provider_type: string; base_url: string; has_key: boolean
  timeout_sec: number; enabled: boolean; notes: string
}
export interface ModelRoute {
  id: number; alias: string; provider_id: number; upstream_model: string; system_prompt: string
  default_max_tokens: number | null; default_temperature: number | null; is_default: boolean; enabled: boolean
}
export interface DeviceKey {
  id: number; name: string; prefix: string; rate_limit_rpm: number; route_ids: number[]
  enabled: boolean; created_at: string; last_used_at: string | null
}
export interface AiGateway {
  providers: Provider[]
  routes: ModelRoute[]
  keys: DeviceKey[]
  sessions: { id: string; ip: string; expires_at: number }[]
  stats: { calls: number; tokens: number; errors: number; latency_ms: number }
  settings: { name?: string; assistant?: boolean }
}
export interface UsageRow {
  id: number; alias: string; provider: string; client: string; ip: string; status: number
  latency_ms: number; prompt_tokens: number; completion_tokens: number
  streaming: boolean; created_at: string
}
export type Resource = 'providers' | 'routes' | 'keys'
const root = '/ai/admin'
export const gateway = {
  overview: () => http.get<AiGateway>(root),
  save: (kind: Resource | 'settings', data: object) => http.post<{ key?: string }>(root + '/' + kind, data),
  remove: (kind: Resource | 'sessions', id: number | string) => http.delete(root + '/' + kind + '/' + id),
  issue: () => http.post<{ key: string }>(root + '/sessions', {}),
  test: (id: number, model = '') => http.post<{ latency_ms: number; models: string[] }>(
    root + '/providers/' + id + '/test', { model }, { timeout: 35_000 }),
  logs: (model: string, before?: number) => http.get<UsageRow[]>(root + '/logs', { params: { model, before } }),
  clear: () => http.delete(root + '/logs'),
}

export interface Attachment { name: string; url: string; mime: string }
export interface Message { role: 'assistant' | 'user'; content: string; files?: Attachment[]; thought?: string }
export function part(file: Attachment) {
  if (file.mime.startsWith('image/')) return { type: 'image_url', image_url: { url: file.url } }
  if (file.mime === 'application/pdf') return { type: 'file', file: { filename: file.name, file_data: file.url } }
  return { type: 'input_audio', input_audio: { data: file.url.split(',')[1], mime_type: file.mime } }
}
export function payload(model: string, messages: Message[]) {
  return JSON.stringify({
    model, stream: true, stream_options: { include_usage: true },
    messages: messages.map(({ role, content, files }) => ({
      role, content: files?.length ? [...(content ? [{ type: 'text', text: content }] : []), ...files.map(part)] : content,
    })),
  })
}
export interface Model { id: string; is_default: boolean }
async function infer(path: string, key: string, init?: RequestInit) {
  const response = await fetch(API_BASE + '/ai/' + path, {
    ...init, credentials: 'omit', redirect: 'error',
    headers: { Authorization: 'Bearer ' + key, 'Content-Type': 'application/json' },
  })
  if (!response.ok) {
    const data = await response.json().catch(() => null)
    throw new Error(data?.error?.message || data?.message || '网关请求失败 ' + response.status)
  }
  return response
}
export async function models(key: string, signal: AbortSignal): Promise<Model[]> {
  const response = await infer('models', key, { signal })
  return (await response.json()).data
}
export async function revoke(key: string) {
  if (key.startsWith('gwt-')) await infer('logout', key, { method: 'POST', keepalive: true })
}
export interface Delta { content?: string; reasoning_content?: string; tokens?: number }
export async function readEvents(stream: ReadableStream<Uint8Array>, emit: (delta: Delta) => void) {
  const reader = stream.getReader()
  const decoder = new TextDecoder()
  let buffer = ''
  try {
    while (true) {
      const { value, done } = await reader.read()
      if (done) throw new Error('连接中断，回答可能不完整')
      buffer += decoder.decode(value, { stream: true })
      const lines = buffer.split('\n')
      buffer = lines.pop() || ''
      for (const line of lines) {
        if (!line.startsWith('data:')) continue
        const data = line.slice(5).trim()
        if (data === '[DONE]') return
        if (!data) continue
        const event = JSON.parse(data)
        if (event.error) throw new Error(event.error.message)
        emit({ ...event.choices?.[0]?.delta, tokens: event.usage?.total_tokens })
      }
    }
  } finally { await reader.cancel().catch(() => {}) }
}
export async function complete(key: string, body: string, signal: AbortSignal, emit: (delta: Delta) => void) {
  if (new Blob([body]).size > 16 * 1024 * 1024) throw new Error('对话超过 16 MiB，请减少附件或新建对话')
  const response = await infer('chat/completions', key, { signal, method: 'POST', body })
  if (!response.body) throw new Error('当前浏览器无法读取流式回答')
  return readEvents(response.body, emit)
}
