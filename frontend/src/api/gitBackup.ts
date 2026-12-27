import { http, LONG_TIMEOUT_MS } from './client'

export type GitMode = 'actions' | 'local'
export type GitSource = { mode: GitMode; github_repo: string }
export interface GitRepo extends GitSource {
  slug: string
  has_token: boolean
  has_data: boolean
  pending: boolean
  last_push_at: string | null
  last_backup_at: string | null
  last_error: string | null
  last_key: string | null
  last_bytes: number | null
  local_url: string
  actions_url: string
  workflow: string
}

export interface StorageSettings {
  enabled: boolean
  interval_hours: number
  endpoint: string
  region: string
  bucket: string
  prefix: string
  path_style: boolean
}

export interface GitStorage extends StorageSettings {
  configured: boolean
  has_credentials: boolean
}

export interface StorageForm extends StorageSettings {
  access_key: string
  secret_key: string
}

export interface GitBackupStatus {
  host: string
  mode: GitMode
  storage: GitStorage
  repos: GitRepo[]
}

// 凭据仅由创建、切换来源和重新生成接口返回，状态列表不缓存明文。
type Issued = { repo: GitRepo; token: string }
const base = '/git-backup'
const path = (slug: string) => `${base}/repos/${encodeURIComponent(slug)}`

export const gitBackup = {
  status: () => http.get<GitBackupStatus>(base + '/status'),
  setMode: (mode: GitMode) => http.put(base + '/mode', { mode }),
  save: (form: StorageForm) => http.put(base + '/storage', form),
  test: () => http.post(base + '/test', {}, { timeout: LONG_TIMEOUT_MS }),
  add: (slug: string, source: GitSource) => http.post<Issued>(base + '/repos', { slug, ...source }),
  changeSource: (slug: string, source: GitSource) => http.put<Issued>(path(slug), source),
  rotate: (slug: string) => http.post<Issued>(path(slug) + '/rotate', {}),
  revoke: (slug: string) => http.post<GitRepo>(path(slug) + '/revoke', {}),
  // 包含打包、完整性校验及对象存储上传（最多 30 分钟）。
  run: (slug: string) => http.post<GitRepo>(path(slug) + '/run', {}, { timeout: 3_600_000 }),
}
