import { effectScope, ref } from 'vue'
import { afterEach, expect, it, vi } from 'vitest'
import { createSshHost, fetchSshHosts, updateSshHost, type SshHost } from '../../api/shell'
import { useShellHosts } from './useShellHosts'

vi.mock('../../api/shell', () => ({
  createSshHost: vi.fn(), updateSshHost: vi.fn(), fetchSshHosts: vi.fn(),
}))
vi.mock('../../composables/useToast', () => ({
  useToast: () => ({ success: vi.fn(), error: vi.fn() }),
}))
vi.mock('../../composables/useDialog', () => ({
  useDialog: () => ({ confirm: async () => true }),
}))

const host: SshHost = {
  id: 1, name: '测试', group_name: '服务器', host: 'example.test', port: 22, username: 'test',
  auth_type: 'key', has_secret: true, has_passphrase: true,
  host_key_fingerprint: null, created_at: '', updated_at: '',
}
afterEach(() => vi.resetAllMocks())

it('刷新列表以最后一次结果为准，移除分组时复位筛选', async () => {
  const scope = effectScope()
  const ui = scope.run(() => useShellHosts(ref(false)))!
  let resolve!: (list: SshHost[]) => void
  vi.mocked(fetchSshHosts).mockImplementationOnce(() => new Promise(done => { resolve = done }))
    .mockResolvedValueOnce([host]).mockResolvedValueOnce([])
  const previous = ui.loadHosts()
  await ui.loadHosts(true)
  resolve([])
  await previous
  expect(ui.sidebar.hostGroups.value).toEqual(['全部', '服务器'])
  ui.sidebar.activeHostGroup.value = '服务器'
  await ui.loadHosts()
  expect(ui.sidebar.activeHostGroup.value).toBe('全部')
  scope.stop()
})

it('新增书签可留空，更新时不发送空凭据覆盖原值', async () => {
  const scope = effectScope()
  const ui = scope.run(() => useShellHosts(ref(false)))!
  vi.mocked(fetchSshHosts).mockResolvedValue([host])
  vi.mocked(createSshHost).mockResolvedValue(host)
  vi.mocked(updateSshHost).mockResolvedValue(host)
  Object.assign(ui.form, { host: ' example.test ', username: ' test ', auth_type: 'key' })
  expect(ui.formDirty.value).toBe(true)
  expect(ui.connectionFromForm()).toMatchObject({ host: host.host, username: host.username, host_id: null })
  await ui.saveBookmark()
  expect(createSshHost).toHaveBeenCalledWith(expect.objectContaining({ secret: null, passphrase: null }))
  expect(ui.formDirty.value).toBe(false)
  expect(ui.selectedHostId.value).toBe(1)
  await ui.saveBookmark()
  expect(updateSshHost).toHaveBeenCalledWith(1, expect.objectContaining({ secret: undefined, passphrase: undefined }))
  ui.form.secret = 'fixture'
  await ui.sidebar.resetForm()
  expect(ui.form.secret).toBe('')
  expect(ui.formDirty.value).toBe(false)
  expect(ui.selectedHostId.value).toBeNull()
  scope.stop()
})
