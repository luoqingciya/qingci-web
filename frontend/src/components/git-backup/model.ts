import type { GitMode, GitRepo, GitStorage, StorageForm } from '../../api/gitBackup'

export const modeNames: Record<GitMode, string> = { actions: 'GitHub Actions', local: '本机 Git 推送' }

export function needsBinding(repo: Pick<GitRepo, 'mode' | 'github_repo'>) {
  return repo.mode === 'actions' && !repo.github_repo
}

export function newStorageForm(saved: GitStorage): StorageForm {
  const { endpoint, bucket, region, prefix, path_style, enabled, interval_hours } = saved
  return { endpoint, bucket, region, prefix, path_style, enabled, interval_hours, access_key: '', secret_key: '' }
}

export function needsCredentials(saved: GitStorage, form: StorageForm) {
  return !saved.has_credentials || saved.endpoint !== form.endpoint.replace(/\/+$/, '') || saved.region !== form.region ||
    saved.bucket !== form.bucket || saved.path_style !== form.path_style
}

export function backupState(repo: Pick<GitRepo, 'has_data' | 'last_error' | 'pending' | 'last_backup_at'>) {
  if (repo.last_error) return { text: '备份失败', tone: 'error' }
  if (!repo.has_data) return { text: '等待推送', tone: 'idle' }
  if (repo.pending || !repo.last_backup_at) return { text: '待备份', tone: 'pending' }
  return { text: '已备份', tone: 'ok' }
}

// 缓存不同路径的 Git 凭据时，避免将一个仓库的密码误用到另一个仓库。
export function pushCommand(url: string) {
  const quoted = "'" + url.replaceAll("'", "'\\''") + "'"
  return `git -c credential.useHttpPath=true push ${quoted} 'refs/heads/*:refs/heads/*' 'refs/tags/*:refs/tags/*'`
}

export type RepoAction = { kind: 'add'; repo?: never } | {
  kind: 'change' | 'rotate' | 'guide' | 'restore'
  repo: GitRepo
}
