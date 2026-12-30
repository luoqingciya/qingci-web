/** 个人 Web 服务平台 API（全部直连 Rust qingci-gateway /api/v1/platform/*）。 */

import type { Paged } from './types/common'
import { http } from './client'

// ---------------- 模块开关 ----------------
export interface PlatformModules {
  home_mode: 'classic' | 'portal'
  enable_blog: boolean
  enable_share: boolean
  enable_exam: boolean
  enable_portal: boolean
  enable_tools: boolean
  enable_sites: boolean
}

export type ModuleBoolKey = Extract<keyof PlatformModules, `enable_${string}`>

export function fetchPlatformModules(): Promise<PlatformModules> {
  return http.get<PlatformModules>('/platform/modules')
}

export function updatePlatformModules(payload: PlatformModules): Promise<PlatformModules> {
  return http.put<PlatformModules>('/platform/modules', payload)
}

// ---------------- 静态网站托管 ----------------
export interface StaticSite {
  id: number
  name: string
  slug: string
  subpath_url: string
  domain: string | null
  mount_mode: 'domain' | 'subpath' | 'both'
  enabled: boolean
  spa_fallback: boolean
  autoindex: boolean
  require_auth: boolean
  index_file: string
  cache_assets: boolean
  file_count: number
  total_bytes: number
  last_deployed_at: string | null
  remark: string
  created_at: string
  updated_at: string
  reload_message?: string
}

export interface StaticSitePayload {
  name: string
  slug: string
  domain?: string | null
  mount_mode: 'domain' | 'subpath' | 'both'
  enabled: boolean
  spa_fallback: boolean
  autoindex: boolean
  require_auth: boolean
  index_file: string
  cache_assets: boolean
  remark: string
}

export interface SiteFileEntry {
  name: string
  path: string
  is_dir: boolean
  size: number
}

export function fetchStaticSites(): Promise<StaticSite[]> {
  return http.get<StaticSite[]>('/platform/sites')
}

export function createStaticSite(payload: StaticSitePayload): Promise<StaticSite> {
  return http.post<StaticSite>('/platform/sites', payload)
}

export function updateStaticSite(
  id: number,
  payload: Partial<StaticSitePayload> & { clear_domain?: boolean },
): Promise<StaticSite> {
  return http.put<StaticSite>(`/platform/sites/${id}`, payload)
}

export function deleteStaticSite(id: number): Promise<{ deleted_id: number }> {
  return http.delete(`/platform/sites/${id}`)
}

export function deployStaticSiteArchive(
  id: number,
  file: File,
  mode: 'replace' | 'merge' = 'replace',
  stripRoot = true,
): Promise<{ site: StaticSite; unpacked_files: number; unpacked_bytes: number }> {
  const form = new FormData()
  form.append('file', file)
  form.append('mode', mode)
  form.append('strip_root', stripRoot ? 'true' : 'false')
  return http.post(`/platform/sites/${id}/deploy`, form, {
    headers: { 'Content-Type': 'multipart/form-data' },
    timeout: 180000,
  })
}

export function fetchSiteFiles(
  id: number,
  path = '',
): Promise<{ path: string; entries: SiteFileEntry[] }> {
  return http.get(`/platform/sites/${id}/files`, { params: { path } })
}

export function uploadSiteFile(
  id: number,
  file: File,
  path = '',
): Promise<{ path: string; file_count: number; total_bytes: number }> {
  const form = new FormData()
  form.append('path', path)
  form.append('file', file)
  return http.post(`/platform/sites/${id}/files`, form, {
    headers: { 'Content-Type': 'multipart/form-data' },
  })
}

export function deleteSiteFile(
  id: number,
  path: string,
): Promise<{ deleted: string; file_count: number; total_bytes: number }> {
  return http.delete(`/platform/sites/${id}/files`, { params: { path } })
}

// ---------------- 重定向规则与健康探针 ----------------
export interface RedirectReload {
  reload_ok?: boolean
  reload_message?: string
}

export interface RedirectRule extends RedirectReload {
  id: number
  name: string
  domain: string
  source_path: string
  target_url: string
  status_code: number
  enabled: boolean
  hits: number
  remark: string
  created_at: string
  updated_at: string
}

export interface RedirectRulePayload {
  name: string
  domain: string
  source_path: string
  target_url: string
  status_code: number
  enabled: boolean
  remark: string
}

export function fetchRedirects(): Promise<RedirectRule[]> {
  return http.get<RedirectRule[]>('/platform/redirects')
}

export function createRedirect(payload: RedirectRulePayload): Promise<RedirectRule> {
  return http.post<RedirectRule>('/platform/redirects', payload)
}

export function updateRedirect(
  id: number,
  payload: Partial<RedirectRulePayload>,
): Promise<RedirectRule> {
  return http.put<RedirectRule>(`/platform/redirects/${id}`, payload)
}

export function deleteRedirect(id: number): Promise<{ deleted_id: number } & RedirectReload> {
  return http.delete(`/platform/redirects/${id}`)
}

export function runHealthProbes(): Promise<{
  checked_proxies: number
  checked_portal: number
  checked_at: string
}> {
  return http.post('/platform/probes/run', {})
}

// ---------------- 个人服务导航门户 ----------------
export interface PortalItem {
  id: number
  name: string
  description: string
  url: string
  icon: string
  category: string
  visibility: 'public' | 'admin'
  open_in_new_tab: boolean
  health_check_url: string
  health_status: 'unknown' | 'up' | 'down' | string
  health_latency_ms: number | null
  last_checked_at: string | null
  sort_order: number
  enabled: boolean
  created_at: string
  updated_at: string
}

export interface PortalItemPayload {
  name: string
  description: string
  url: string
  icon: string
  category: string
  visibility: 'public' | 'admin'
  open_in_new_tab: boolean
  health_check_url: string
  sort_order: number
  enabled: boolean
}

export function fetchPublicPortal(): Promise<{ authenticated: boolean; items: PortalItem[] }> {
  return http.get('/platform/portal')
}

export function fetchAdminPortalItems(signal?: AbortSignal): Promise<PortalItem[]> {
  return http.get<PortalItem[]>('/platform/portal/items', { signal })
}

export function createPortalItem(payload: PortalItemPayload): Promise<PortalItem> {
  return http.post<PortalItem>('/platform/portal/items', payload)
}

export function updatePortalItem(
  id: number,
  payload: Partial<PortalItemPayload>,
): Promise<PortalItem> {
  return http.put<PortalItem>(`/platform/portal/items/${id}`, payload)
}

export function deletePortalItem(id: number): Promise<{ deleted_id: number }> {
  return http.delete(`/platform/portal/items/${id}`)
}

export function syncPortalServices(): Promise<{ added: number }> {
  return http.post('/platform/portal/sync-services', {})
}

// ---------------- 短链接 ----------------
export interface ShortLink {
  id: number
  code: string
  short_path: string
  target_url: string
  title: string
  clicks: number
  max_clicks: number | null
  expires_at: string | null
  enabled: boolean
  created_at: string
  updated_at: string
}

export function fetchShortLinkPage(page: number, page_size: number) {
  return http.get<Paged<ShortLink>>('/platform/shortlinks', { params: { page, page_size } })
}

export function fetchShortLinks(): Promise<ShortLink[]> {
  return http.get<ShortLink[]>('/platform/shortlinks')
}

export function createShortLink(payload: {
  code?: string
  target_url: string
  title?: string
  max_clicks?: number | null
  expires_at?: string | null
  enabled?: boolean
}): Promise<ShortLink> {
  return http.post<ShortLink>('/platform/shortlinks', payload)
}

export function updateShortLink(
  id: number,
  payload: Partial<{
    code: string
    target_url: string
    title: string
    max_clicks: number | null
    clear_max_clicks: boolean
    expires_at: string | null
    clear_expires_at: boolean
    enabled: boolean
  }>,
): Promise<ShortLink> {
  return http.put<ShortLink>(`/platform/shortlinks/${id}`, payload)
}

export function deleteShortLink(id: number): Promise<{ deleted_id: number }> {
  return http.delete(`/platform/shortlinks/${id}`)
}

// ---------------- 加密剪贴板 ----------------
export interface PasteMeta {
  id: number
  slug: string
  share_path: string
  title: string
  language: string
  has_password: boolean
  burn_after_read: boolean
  max_views: number | null
  views: number
  expires_at: string | null
  created_at: string
  locked?: boolean
  content?: string
  burned?: boolean
}

export function fetchPastes(): Promise<PasteMeta[]> {
  return http.get<PasteMeta[]>('/platform/pastes')
}

export function createPaste(payload: {
  title: string
  language: string
  content: string
  password?: string
  burn_after_read?: boolean
  max_views?: number | null
  expire_hours?: number | null
}): Promise<PasteMeta> {
  return http.post<PasteMeta>('/platform/pastes', payload)
}

export function deletePaste(id: number): Promise<{ deleted_id: number }> {
  return http.delete(`/platform/pastes/${id}`)
}

export function fetchPublicPaste(slug: string): Promise<PasteMeta> {
  return http.get<PasteMeta>(`/platform/pastes/s/${slug}`)
}

export function unlockPublicPaste(slug: string, password = ''): Promise<PasteMeta> {
  return http.post<PasteMeta>(`/platform/pastes/s/${slug}/unlock`, { password })
}

// ---------------- 文件中转站 ----------------
export interface FileDropMeta {
  id: number
  token: string
  share_path: string
  filename: string
  content_type: string
  size_bytes: number
  sha256: string
  has_password: boolean
  max_downloads: number | null
  downloads: number
  expires_at: string | null
  remark: string
  created_at: string
}

export function fetchFileDrops(): Promise<FileDropMeta[]> {
  return http.get<FileDropMeta[]>('/platform/drops')
}

export function uploadFileDrop(payload: {
  file: File
  password?: string
  expire_hours?: number
  max_downloads?: number | null
  remark?: string
}): Promise<FileDropMeta> {
  const form = new FormData()
  form.append('file', payload.file)
  if (payload.password) form.append('password', payload.password)
  if (payload.expire_hours !== undefined) form.append('expire_hours', String(payload.expire_hours))
  if (payload.max_downloads) form.append('max_downloads', String(payload.max_downloads))
  if (payload.remark) form.append('remark', payload.remark)
  return http.post<FileDropMeta>('/platform/drops', form, {
    headers: { 'Content-Type': 'multipart/form-data' },
    timeout: 180000,
  })
}

export function deleteFileDrop(id: number): Promise<{ deleted_id: number }> {
  return http.delete(`/platform/drops/${id}`)
}

export function fetchPublicFileDrop(token: string): Promise<FileDropMeta> {
  return http.get<FileDropMeta>(`/platform/drops/s/${token}`)
}

// ---------------- HTTP 定时任务 / Webhook ----------------
export interface CronJob {
  id: number
  name: string
  enabled: boolean
  schedule_type: 'interval' | 'daily'
  interval_minutes: number
  daily_hour: number
  daily_minute: number
  method: string
  url: string
  headers_json: string
  body: string
  timeout_secs: number
  expected_status: number
  notify_on_failure: boolean
  running: boolean
  last_run_at: string | null
  last_status: 'pending' | 'ok' | 'failed'
  last_http_code: number | null
  last_duration_ms: number | null
  last_error: string
  created_at: string
  updated_at: string
}

export interface CronLog {
  id: number
  job_id: number
  trigger: string
  success: boolean
  http_code: number | null
  duration_ms: number
  response_snippet: string
  error_message: string
  created_at: string
}

export function fetchCronJobs(signal?: AbortSignal): Promise<CronJob[]> {
  return http.get<CronJob[]>('/platform/cron', { signal })
}

export function createCronJob(payload: Partial<CronJob> & { name: string; url: string }): Promise<CronJob> {
  return http.post<CronJob>('/platform/cron', payload)
}

export function updateCronJob(id: number, payload: Partial<CronJob>): Promise<CronJob> {
  return http.put<CronJob>(`/platform/cron/${id}`, payload)
}

export function deleteCronJob(id: number): Promise<{ deleted_id: number }> {
  return http.delete(`/platform/cron/${id}`)
}

export function runCronJobNow(id: number): Promise<{
  job_id: number
  success: boolean
  http_code: number | null
  duration_ms: number
  error_message: string
}> {
  return http.post(`/platform/cron/${id}/run`, {}, { timeout: 90_000 })
}

export function fetchCronLogs(id: number, signal?: AbortSignal): Promise<CronLog[]> {
  return http.get<CronLog[]>(`/platform/cron/${id}/logs`, { signal })
}

// ---------------- Rust 网关流量可观测性 ----------------
export interface TrafficSummary {
  started_at: string
  total_requests: number
  status_2xx: number
  status_3xx: number
  status_4xx: number
  status_5xx: number
  avg_latency_ms: number
  top_paths: { path: string; count: number }[]
  hourly: { hour: string; count: number; errors?: number; latency_ms?: number }[]
}

export function fetchTrafficSummary(): Promise<TrafficSummary> {
  return http.get<TrafficSummary>('/platform/traffic/summary')
}

export function resetTrafficSummary(): Promise<TrafficSummary> {
  return http.post<TrafficSummary>('/platform/traffic/reset', {})
}

export interface SiteRelease {
  version: number
  file_count: number
  total_bytes: number
}

export function fetchSiteReleases(id: number): Promise<{ site: StaticSite; items: SiteRelease[] }> {
  return http.get(`/platform/sites/${id}/releases`)
}

export function restoreSiteRelease(id: number, version: number): Promise<StaticSite> {
  return http.post(`/platform/sites/${id}/releases/${version}/restore`)
}
