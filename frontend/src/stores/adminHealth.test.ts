import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { fetchMe, fetchSetupStatus } from '../api/auth'
import { ApiError } from '../api/client'
import { fetchServerStatus, type ServerStatus } from '../api/system'
import { useAuthStore } from './auth'
import { useAdminHealth } from './adminHealth'

vi.mock('../api/auth', () => ({ fetchMe: vi.fn(), fetchSetupStatus: vi.fn(), logout: vi.fn() }))
vi.mock('../api/system', () => ({ fetchServerStatus: vi.fn() }))
vi.mock('../api/backup', () => ({ fetchBackupStatus: async () => ({ records: [] }) }))
vi.mock('../api/ops', () => ({ fetchAlertHistory: async () => ({ items: [] }) }))
vi.mock('../api/platform', () => ({ fetchAdminPortalItems: async () => [] }))
vi.mock('../api/ssl', () => ({ fetchProxyRules: async () => [] }))

const user = { id: 1, username: 'admin', display_name: '管理员' }
const sample = { collected_at: '2026-12-27T00:00:00Z' } as ServerStatus

beforeEach(() => {
  setActivePinia(createPinia())
  vi.resetAllMocks()
  useAuthStore().user = user
  vi.mocked(fetchServerStatus).mockResolvedValue(sample)
})

describe('后台会话与监控数据', () => {
  it('服务器页和通知栏同时采样只请求一次，完成后可再次拉取实时数据', async () => {
    const health = useAdminHealth()
    await Promise.all([health.refresh(), health.readServer()])
    expect(fetchServerStatus).toHaveBeenCalledTimes(1)
    expect(health.server).toEqual(sample)
    await health.readServer()
    expect(fetchServerStatus).toHaveBeenCalledTimes(2)
  })

  it('会话失效立即清空缓存，旧请求无法在同账号重新登录后覆盖新数据', async () => {
    const auth = useAuthStore()
    const health = useAdminHealth()
    await health.refresh()
    let finish!: (status: ServerStatus) => void
    vi.mocked(fetchServerStatus).mockReturnValueOnce(new Promise(resolve => { finish = resolve }))
    const old = health.refresh(true)
    const signal = vi.mocked(fetchServerStatus).mock.lastCall?.[0]
    auth.markSessionExpired()
    expect(signal?.aborted).toBe(true)
    expect(health.server).toBeUndefined()
    expect(health.history).toBeUndefined()
    expect(health.loading).toBe(false)

    auth.user = user
    await health.refresh()
    finish({ ...sample, collected_at: '2026-12-26T00:00:00Z' })
    await old
    expect(health.server).toEqual(sample)
    await auth.logout()
    expect(health.server).toBeUndefined()
  })

  it('退出后忽略还在途的初始化和账号查询', async () => {
    const auth = useAuthStore()
    vi.mocked(fetchMe).mockResolvedValue(user)
    vi.mocked(fetchSetupStatus).mockResolvedValue({ initialized: true, has_passkey: true, requires_token: true })
    const loading = Promise.all([auth.ensureLoaded(), auth.refreshUser()])
    auth.markSessionExpired()
    await loading
    expect(fetchMe).toHaveBeenCalledTimes(1)
    expect(auth.user).toBeNull()
    expect(auth.hasPasskey).toBe(false)
  })

  it('账号接口确认过期后忽略更早的成功响应', async () => {
    const auth = useAuthStore()
    let finish!: (data: typeof user) => void
    vi.mocked(fetchMe)
      .mockReturnValueOnce(new Promise(resolve => { finish = resolve }))
      .mockRejectedValueOnce(new ApiError('会话过期', 20006))
    const earlier = auth.refreshUser()
    await auth.refreshUser()
    finish(user)
    await earlier
    expect(auth.user).toBeNull()
  })
})
