import { describe, expect, it, vi } from 'vitest'

import { getLearnerKey } from './learner'

function fakeStorage(): {
  getItem: (key: string) => string | null
  setItem: (key: string, value: string) => void
  data: Map<string, string>
} {
  const data = new Map<string, string>()
  return {
    data,
    getItem: (key) => data.get(key) ?? null,
    setItem: (key, value) => void data.set(key, value),
  }
}

describe('getLearnerKey', () => {
  it('首次调用生成并持久化 UUID', () => {
    const storage = fakeStorage()
    const key = getLearnerKey(storage)

    expect(key).toMatch(/^[0-9a-f-]{36}$/)
    expect(storage.data.get('qingci:learner-key')).toBe(key)
  })

  it('再次调用复用已有标识', () => {
    const storage = fakeStorage()
    const first = getLearnerKey(storage)
    expect(getLearnerKey(storage)).toBe(first)
  })

  it('旧数据损坏（不符合规则）时重新生成', () => {
    const storage = fakeStorage()
    storage.data.set('qingci:learner-key', 'short')
    const key = getLearnerKey(storage)

    expect(key).toMatch(/^[0-9a-f-]{36}$/)
    expect(storage.data.get('qingci:learner-key')).toBe(key)
  })

  it('在无 randomUUID 的 HTTP 页面用随机字节生成并复用 UUID v4', () => {
    const storage = fakeStorage()
    vi.stubGlobal('crypto', { getRandomValues: crypto.getRandomValues.bind(crypto) })
    try {
      const key = getLearnerKey(storage)
      expect(key).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/)
      expect(getLearnerKey(storage)).toBe(key)
    } finally { vi.unstubAllGlobals() }
  })

  it('存储不可用时回落到会话内随机值', () => {
    const key = getLearnerKey(null)
    expect(getLearnerKey(null)).toBe(key)
    expect(key).toMatch(/^[0-9a-f-]{36}$/)
  })
})
