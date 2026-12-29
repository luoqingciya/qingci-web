/** 后台远程终端（WebSSH）API：主机书签、TOFU 指纹管理与 Rust 网关一次性加密票据。 */
import { API_PREFIX } from './base'
import { API_BASE, http } from './client'

export type SshAuthType = 'password' | 'key'

export interface SshHost {
  id: number
  name: string
  group_name: string
  host: string
  port: number
  username: string
  auth_type: SshAuthType
  has_secret: boolean
  has_passphrase: boolean
  host_key_fingerprint: string | null
  created_at: string
  updated_at: string
}

export interface SshHostWritePayload {
  name: string
  group_name?: string
  host: string
  port: number
  username: string
  auth_type: SshAuthType
  secret?: string | null
  passphrase?: string | null
}

export interface SshTicketPayload {
  host_id?: number | null
  host?: string
  port?: number
  username?: string
  auth_type?: SshAuthType
  password?: string
  private_key?: string
  passphrase?: string
  cols: number
  rows: number
}

export interface SshTicketResult {
  ticket: string
  ws_path: string
  expires_in: number
}

export function fetchSshHosts(): Promise<SshHost[]> {
  return http.get<SshHost[]>('/shell/hosts')
}

export function createSshHost(payload: SshHostWritePayload): Promise<SshHost> {
  return http.post<SshHost>('/shell/hosts', payload)
}

export function updateSshHost(
  id: number,
  payload: Partial<SshHostWritePayload>,
): Promise<SshHost> {
  return http.put<SshHost>(`/shell/hosts/${id}`, payload)
}

export function deleteSshHost(id: number): Promise<null> {
  return http.delete<null>(`/shell/hosts/${id}`)
}

export function pinSshFingerprint(id: number, fingerprint: string): Promise<SshHost> {
  return http.post<SshHost>(`/shell/hosts/${id}/fingerprint`, { fingerprint })
}

export function clearSshFingerprint(id: number): Promise<SshHost> {
  return http.delete<SshHost>(`/shell/hosts/${id}/fingerprint`)
}

export function issueSshTicket(payload: SshTicketPayload, signal?: AbortSignal): Promise<SshTicketResult> {
  return http.post<SshTicketResult>('/shell/ticket', payload, { signal })
}

/** WebSSH 使用与票据请求相同的网关，按页面或网关协议选择 ws / wss。 */
export function shellWsUrl(wsPath = API_PREFIX + '/shell/ws'): string {
  const url = new URL(API_BASE, window.location.origin)
  url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:'
  if (!wsPath.startsWith(API_PREFIX + '/')) throw new Error('终端票据的 WebSocket 路径无效')
  url.pathname += wsPath.slice(API_PREFIX.length)
  return url.href
}

export interface ShellSnippetRecord {
  id: number
  name: string
  command: string
  category: string
  sort_order: number
  created_at: string
  updated_at: string
}

export function fetchShellSnippets(): Promise<ShellSnippetRecord[]> {
  return http.get<ShellSnippetRecord[]>('/shell/snippets')
}

export function createShellSnippet(payload: {
  name: string
  command: string
  category?: string
  sort_order?: number
}): Promise<ShellSnippetRecord> {
  return http.post<ShellSnippetRecord>('/shell/snippets', payload)
}

export function updateShellSnippet(
  id: number,
  payload: { name?: string; command?: string; category?: string; sort_order?: number },
): Promise<ShellSnippetRecord> {
  return http.put<ShellSnippetRecord>(`/shell/snippets/${id}`, payload)
}

export function deleteShellSnippet(id: number): Promise<null> {
  return http.delete<null>(`/shell/snippets/${id}`)
}
