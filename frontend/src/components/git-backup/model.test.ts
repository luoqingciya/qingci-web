import { describe, expect, it } from 'vitest'
import type { GitStorage } from '../../api/gitBackup'
import { backupState, needsBinding, needsCredentials, newStorageForm, pushCommand } from './model'

const saved: GitStorage = {
  configured: true, has_credentials: true, enabled: true, interval_hours: 24,
  endpoint: 'https://s3.example.org', region: 'us-east-1', bucket: 'backups',
  prefix: 'git', path_style: true,
}

describe('Git 备份配置', () => {
  it('只携带可编辑字段，初次配置必须输入密钥', () => {
    const form = newStorageForm(saved)
    expect(form).not.toHaveProperty('configured')
    expect(form).not.toHaveProperty('has_credentials')
    expect(form.access_key).toBe('')
    expect(form.secret_key).toBe('')
    expect(needsCredentials({ ...saved, has_credentials: false }, form)).toBe(true)
  })

  it.each([
    { endpoint: 'https://new.example.org' }, { region: 'other' },
    { bucket: 'other' }, { path_style: false },
  ])('更换存储目标 %o 必须重新输入密钥', (change) => {
    expect(needsCredentials(saved, { ...newStorageForm(saved), ...change })).toBe(true)
  })

  it('修改计划或对象前缀可保留已有密钥', () => {
    expect(needsCredentials(saved, {
      ...newStorageForm(saved), prefix: 'archive', interval_hours: 6, enabled: false,
      endpoint: saved.endpoint + '/',
    })).toBe(false)
  })
})

describe('Git 备份接入与状态', () => {
  it('全站切到 Actions 时，原本机仓库需要先绑定 GitHub', () => {
    expect(needsBinding({ mode: 'actions', github_repo: '' })).toBe(true)
    expect(needsBinding({ mode: 'actions', github_repo: 'owner/repo' })).toBe(false)
    expect(needsBinding({ mode: 'local', github_repo: '' })).toBe(false)
  })

  it('本机推送覆盖分支与标签，按仓库路径区分凭据', () => {
    const command = pushCommand('https://git@git.example.org/project.git')
    expect(command).toContain('credential.useHttpPath=true')
    expect(command).toContain("'https://git@git.example.org/project.git'")
    expect(command).toContain("'refs/heads/*:refs/heads/*'")
    expect(command).toContain("'refs/tags/*:refs/tags/*'")
  })

  it('已有备份后有新推送或错误时，优先展示待处理状态', () => {
    const data = { has_data: true, last_backup_at: '2026-01-01T00:00:00Z', last_error: null, pending: false }
    expect(backupState(data).tone).toBe('ok')
    expect(backupState({ ...data, pending: true }).text).toBe('待备份')
    expect(backupState({ ...data, pending: true, last_error: '访问被拒绝' }).text).toBe('备份失败')
    expect(backupState({ ...data, last_backup_at: null, has_data: false }).text).toBe('等待推送')
  })
})
