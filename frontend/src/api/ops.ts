/** 后台运维中心 API：主动告警配置、运行日志查看与安全操作审计。 */
import { API_BASE, http } from './client'

export type WebhookProvider = 'generic' | 'wecom' | 'dingtalk' | 'bark' | 'telegram'
export type LogSource = 'app' | 'gateway' | 'nginx_error' | 'nginx_access'

export interface OpsAlertConfig {
  enabled: boolean
  smtp_enabled: boolean
  smtp_host: string
  smtp_port: number
  smtp_user: string
  has_smtp_password: boolean
  smtp_from: string
  notify_email: string
  env_smtp_ready: boolean

  webhook_enabled: boolean
  webhook_provider: WebhookProvider | string
  has_webhook_url: boolean
  has_webhook_secret: boolean

  alert_ssl_failure: boolean
  alert_ssl_expiring_days: number
  alert_backup_failure: boolean
  alert_resource_enabled: boolean
  disk_threshold_pct: number
  memory_threshold_pct: number
  todo_digest_enabled: boolean
  todo_digest_hour: number
  cooldown_minutes: number
  quiet_hours_enabled: boolean
  quiet_start_hour: number
  quiet_end_hour: number
  alert_login_new_device: boolean
  alert_recovery_enabled: boolean
  audit_retain_days: number
  updated_at: string | null
}

export interface OpsAlertConfigPayload {
  enabled: boolean
  smtp_enabled: boolean
  smtp_host: string
  smtp_port: number
  smtp_user: string
  smtp_password?: string | null
  smtp_from: string
  notify_email: string

  webhook_enabled: boolean
  webhook_provider: WebhookProvider
  webhook_url?: string | null
  webhook_secret?: string | null

  alert_ssl_failure: boolean
  alert_ssl_expiring_days: number
  alert_backup_failure: boolean
  alert_resource_enabled: boolean
  disk_threshold_pct: number
  memory_threshold_pct: number
  todo_digest_enabled: boolean
  todo_digest_hour: number
  cooldown_minutes: number
  quiet_hours_enabled: boolean
  quiet_start_hour: number
  quiet_end_hour: number
  alert_login_new_device: boolean
  alert_recovery_enabled: boolean
  audit_retain_days: number
}

export interface OpsAlertHistoryItem {
  id: number
  alert_key: string
  subject: string
  level: string
  status: 'sent' | 'failed' | 'suppressed' | 'recovered' | string
  channels: string
  detail: string
  created_at: string | null
}

export interface OpsAlertHistoryPage {
  items: OpsAlertHistoryItem[]
  total: number
  page: number
  page_size: number
}

export interface RuntimeSettingsView {
  ai_enabled: boolean | null
  ai_base_url: string
  has_ai_api_key: boolean
  ai_model: string
  ai_timeout: number | null
  upload_max_size_mb: number | null
  image_max_edge: number | null
  image_quality: number | null
  db_maintenance_interval_hours: number | null
  snapshot_retain_days: number | null
  defaults: {
    ai_enabled: boolean
    ai_base_url: string
    has_ai_api_key: boolean
    ai_model: string
    ai_timeout: number
    upload_max_size_mb: number
    image_max_edge: number
    image_quality: number
    db_maintenance_interval_hours: number
    snapshot_retain_days: number
  }
}

export interface RuntimeSettingsPayload {
  ai_enabled: boolean | null
  ai_base_url?: string | null
  ai_api_key?: string | null
  clear_ai_api_key?: boolean
  ai_model?: string | null
  ai_timeout?: number | null
  upload_max_size_mb?: number | null
  image_max_edge?: number | null
  image_quality?: number | null
  db_maintenance_interval_hours?: number | null
  snapshot_retain_days?: number | null
}

export interface OpsAlertTestResult {
  sent: boolean
  skipped: boolean
  reason: string | null
  smtp: { ok: boolean; error: string | null } | null
  webhook: { ok: boolean; error: string | null } | null
}

export interface LogSourceMeta {
  key: LogSource | string
  label: string
  available: boolean
  size_bytes: number
}

export interface RuntimeLogsResult {
  source: string
  label: string
  origin: 'file' | 'memory' | 'missing' | string
  path: string
  file_size_bytes: number
  line_count: number
  levels: string[]
  lines: string[]
  sources: LogSourceMeta[]
}

export interface OpsAuditLog {
  id: number
  module: string
  action: string
  level: 'info' | 'warning' | 'error' | string
  actor: string
  ip_address: string
  target: string
  detail: string
  created_at: string | null
}

export interface OpsAuditLogPage {
  items: OpsAuditLog[]
  total: number
  page: number
  page_size: number
}

export function fetchAlertConfig(): Promise<OpsAlertConfig> {
  return http.get<OpsAlertConfig>('/ops/alerts/config')
}

export function updateAlertConfig(payload: OpsAlertConfigPayload): Promise<OpsAlertConfig> {
  return http.put<OpsAlertConfig>('/ops/alerts/config', payload)
}

export function testAlertChannel(
  channel: 'all' | 'smtp' | 'webhook' = 'all',
): Promise<OpsAlertTestResult> {
  return http.post<OpsAlertTestResult>('/ops/alerts/test', { channel })
}

export function fetchRuntimeLogs(params: {
  source?: LogSource
  lines?: number
  keyword?: string
  level?: string
}, signal?: AbortSignal): Promise<RuntimeLogsResult> {
  const qs = new URLSearchParams()
  if (params.source) qs.set('source', params.source)
  if (params.lines) qs.set('lines', String(params.lines))
  if (params.keyword?.trim()) qs.set('keyword', params.keyword.trim())
  if (params.level?.trim()) qs.set('level', params.level.trim())
  const suffix = qs.toString() ? `?${qs.toString()}` : ''
  return http.get<RuntimeLogsResult>(`/ops/logs${suffix}`, { signal })
}

export function fetchAuditLogs(params: {
  module?: string
  level?: string
  keyword?: string
  page?: number
  page_size?: number
}): Promise<OpsAuditLogPage> {
  const qs = new URLSearchParams()
  if (params.module) qs.set('module', params.module)
  if (params.level) qs.set('level', params.level)
  if (params.keyword?.trim()) qs.set('keyword', params.keyword.trim())
  if (params.page) qs.set('page', String(params.page))
  if (params.page_size) qs.set('page_size', String(params.page_size))
  const suffix = qs.toString() ? `?${qs.toString()}` : ''
  return http.get<OpsAuditLogPage>(`/ops/audit${suffix}`)
}

export function fetchAlertHistory(page = 1, pageSize = 15, signal?: AbortSignal): Promise<OpsAlertHistoryPage> {
  return http.get<OpsAlertHistoryPage>(`/ops/alerts/history?page=${page}&page_size=${pageSize}`, { signal })
}

export function logDownloadUrl(source: LogSource): string {
  return `${API_BASE}/ops/logs/download?source=${encodeURIComponent(source)}`
}

export function banIpAddress(
  ip: string, reason = '',
): Promise<{ ip: string; already_banned: boolean; total_banned: number; reload_message: string }> {
  return http.post('/ops/ip-ban', { ip, reason })
}

export function fetchRuntimeSettings(): Promise<RuntimeSettingsView> {
  return http.get<RuntimeSettingsView>('/ops/runtime-settings')
}

export function updateRuntimeSettings(
  payload: RuntimeSettingsPayload,
): Promise<RuntimeSettingsView> {
  return http.put<RuntimeSettingsView>('/ops/runtime-settings', payload)
}

export interface LoginPolicy {
  requests_per_minute: number
  burst: number
  failure_limit: number
  window_minutes: number
  ban_minutes: number
}
export interface IpBan {
  kind: 'auto' | 'manual'
  ip: string
  reason: string
  blocked_at: string | null
  until: string | null
  remaining: number | null
}
export function fetchProtection(signal?: AbortSignal) {
  return http.get<{rules: LoginPolicy; bans: IpBan[]; reload_enabled: boolean}>('/ops/login-protection', { signal })
}
export function saveProtection(rules: LoginPolicy) {
  return http.put<LoginPolicy>('/ops/login-protection', rules)
}
export function releaseBan({ip, kind}: IpBan) {
  return http.post('/ops/ip-unban', {ip, kind})
}

export interface RequestPolicy {
  block_collectors: boolean
  content_per_minute: number
  content_burst: number
  search_per_minute: number
  api_per_second: number
  strike_limit: number
  cooldown_minutes: number
}

export interface RequestProtection {
  rules: RequestPolicy
  defaults: RequestPolicy
  collectors: string[]
  denied: number
  throttled: number
  total: number
  bans: { ip: string; remaining: number; reason: string }[]
}

const protectionUrl = '/ops/request-protection'
export function fetchRequestProtection(ip: string, signal?: AbortSignal) {
  return http.get<RequestProtection>(protectionUrl, { params: { ip }, signal })
}
export function saveRequestProtection(policy: RequestPolicy) {
  return http.put<RequestPolicy>(protectionUrl, policy)
}
export function releaseContentBan(ip: string) {
  return http.post(protectionUrl + '/release', { ip })
}
