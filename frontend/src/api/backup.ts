/** 后台 WebDAV 全量/增量备份与恢复 API。 */
import { API_BASE, http } from './client'

export type BackupMode = 'full' | 'incremental'

export interface WebDavConfig {
  enabled: boolean
  url: string
  username: string
  has_password: boolean
  remote_dir: string
  auto_interval_hours: number
  preferred_hour: number | null
  auto_mode: BackupMode
  full_every_n: number
  retention_count: number
  include_uploads: boolean
  verify_tls: boolean
  last_backup_at: string | null
  last_error: string | null
  updated_at: string | null
}

export interface WebDavConfigPayload {
  enabled: boolean
  url: string
  username: string
  password?: string | null
  clear_password?: boolean
  remote_dir: string
  auto_interval_hours: number
  preferred_hour?: number | null
  auto_mode: BackupMode
  full_every_n: number
  retention_count: number
  include_uploads: boolean
  verify_tls: boolean
}

export interface WebDavTestPayload {
  url?: string
  username?: string
  password?: string
  remote_dir?: string
  verify_tls?: boolean
}

export interface WebDavTestResult {
  ok: boolean
  target_url: string
  remote_backup_files: number
}

export interface BackupRecord {
  id: number
  backup_id: string
  mode: BackupMode | string
  trigger: 'manual' | 'auto' | 'synced' | string
  status: 'success' | 'failed' | string
  filename: string
  base_backup_id: string | null
  parent_backup_id: string | null
  size_bytes: number
  db_tables_total: number
  db_tables_changed: number
  files_total: number
  files_changed: number
  files_deleted: number
  app_version: string
  alembic_revision: string
  error_message: string | null
  created_at: string
  chain_depth: number
  dependents_count: number
}

export interface BackupStatusSummary {
  config: WebDavConfig
  total_backups: number
  total_bytes: number
  latest_backup: BackupRecord | null
  records: BackupRecord[]
  integrity_checks: BackupCheck[]
  restore_history: RestoreEvent[]
}

export interface BackupCheck {
  backup_id: string
  at: string
  passed: boolean
  credentials_readable: boolean | null
}

export interface RestoreEvent {
  backup_id: string
  at: string
  success: boolean
  database: boolean
  uploads: boolean
  preserve_security: boolean
}

export interface BackupRunResult {
  record: BackupRecord
  pruned_count: number
  fallback_to_full: boolean
  skipped: boolean
  prune_warning: boolean
}

export interface BackupSyncResult {
  remote_total: number
  imported: number
  skipped: number
  errors: string[]
}

export interface BackupRestoreResult {
  backup_id: string
  chain_length: number
  restored_db: boolean
  restored_uploads: boolean
  restored_tables: number
  restored_rows: number
  restored_files: number
  removed_files: number
  restored_certs?: number
}

export interface RecoveryBundleResult {
  exported_at: string
  app_name: string
  site_domain: string
  rp_origin: string
  secrets: {
    FERNET_KEY: string
    SECRET_KEY: string
  }
  secrets_env_snippet: string
  restore_guide: string[]
}

export function fetchBackupStatus(signal?: AbortSignal): Promise<BackupStatusSummary> {
  return http.get<BackupStatusSummary>('/backup/status', { signal })
}

export function updateWebDavConfig(payload: WebDavConfigPayload): Promise<WebDavConfig> {
  return http.put<WebDavConfig>('/backup/config', payload)
}

export function testWebDavConnection(payload: WebDavTestPayload): Promise<WebDavTestResult> {
  return http.post<WebDavTestResult>('/backup/test', payload)
}

export function runWebDavBackup(
  mode: BackupMode,
  includeUploads?: boolean,
): Promise<BackupRunResult> {
  return http.post<BackupRunResult>('/backup/run', {
    mode,
    ...(includeUploads !== undefined ? { include_uploads: includeUploads } : {}),
  }, { timeout: 600_000 })
}

export function syncRemoteBackups(): Promise<BackupSyncResult> {
  return http.post<BackupSyncResult>('/backup/sync', {}, { timeout: 600_000 })
}

export interface RestorePreview {
  chain: string[]
  tables: number
  security_tables: string[]
  preserved_tables: string[]
  skipped_tables: string[]
  uploads: { add: number; replace: number; remove: number } | null
}

export function previewRestore(id: string) {
  return http.get<RestorePreview>(`/backup/records/${encodeURIComponent(id)}/preview`)
}

export function verifyWebDavBackup(id: string) {
  return http.post<{ chain_length: number; tables: number; files: number; credentials_readable: boolean }>(
    `/backup/records/${encodeURIComponent(id)}/verify`, {}, { timeout: 600_000 },
  )
}

export function restoreWebDavBackup(
  backupId: string,
  payload: { restore_db: boolean; restore_uploads: boolean; preserve_security: boolean },
): Promise<BackupRestoreResult> {
  return http.post<BackupRestoreResult>(`/backup/records/${encodeURIComponent(backupId)}/restore`, payload, { timeout: 600_000 })
}

export function deleteWebDavBackup(
  backupId: string,
  options: { cascade?: boolean; delete_remote?: boolean } = {},
): Promise<{ deleted_ids: string[]; deleted_count: number }> {
  const params = new URLSearchParams()
  if (options.cascade) params.set('cascade', 'true')
  if (options.delete_remote === false) params.set('delete_remote', 'false')
  const qs = params.toString()
  return http.delete<{ deleted_ids: string[]; deleted_count: number }>(
    `/backup/records/${encodeURIComponent(backupId)}${qs ? `?${qs}` : ''}`,
  )
}

export function exportRecoveryBundle(password: string): Promise<RecoveryBundleResult> {
  return http.post<RecoveryBundleResult>('/backup/recovery-bundle', { password })
}

export async function downloadLocalSnapshot(includeUploads = true): Promise<string> {
  const resp = await fetch(`${API_BASE}/backup/local-export`, {
    method: 'POST',
    credentials: 'include',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ include_uploads: includeUploads }),
  })
  if (!resp.ok) {
    let msg = `导出失败（HTTP ${resp.status}）`
    try {
      const data = await resp.json()
      if (data?.message) msg = String(data.message)
    } catch {
      // ignore non-json error body
    }
    throw new Error(msg)
  }
  const cd = resp.headers.get('Content-Disposition') || ''
  const match = cd.match(/filename="?([^";]+)"?/i)
  const filename =
    match?.[1] || `qingci-local-snapshot-${new Date().toISOString().slice(0, 10)}.tar.gz`
  const blob = await resp.blob()
  const url = URL.createObjectURL(blob)
  const a = document.createElement('a')
  a.href = url
  a.download = filename
  document.body.appendChild(a)
  a.click()
  a.remove()
  URL.revokeObjectURL(url)
  return filename
}
