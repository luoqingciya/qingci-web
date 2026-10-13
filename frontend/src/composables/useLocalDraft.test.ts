import { describe, expect, it } from 'vitest'

import { useLocalDraft, type DraftStorage } from './useLocalDraft'

/** 内存版存储：避免引入 DOM 环境，也便于断言写入内容。 */
function memoryStorage(initial: Record<string, string> = {}): DraftStorage & {
  data: Record<string, string>
} {
  const data = { ...initial }
  return {
    data,
    getItem: (key) => data[key] ?? null,
    setItem: (key, value) => {
      data[key] = value
    },
    removeItem: (key) => {
      delete data[key]
    },
  }
}

const KEY = 'qingci:post-draft:1'

describe('useLocalDraft', () => {
  it('保存后能取出同一份数据，且取出即清除', () => {
    const storage = memoryStorage()
    const draft = useLocalDraft<{ title: string }>(() => KEY, storage)

    draft.save({ title: '标题' })

    expect(draft.take()).toEqual({ title: '标题' })
    // 已清除：再取一次拿不到
    expect(draft.take()).toBeNull()
    expect(storage.data[KEY]).toBeUndefined()
  })

  it('check 只在本地比服务端新时提示恢复', () => {
    const storage = memoryStorage()
    const draft = useLocalDraft<{ title: string }>(() => KEY, storage)
    draft.save({ title: 'x' })
    const savedAt = JSON.parse(storage.data[KEY]).savedAt as string

    // 服务端更新时间更晚 → 本地没有价值，不提示且顺手清掉
    draft.check(new Date(Date.parse(savedAt) + 60_000).toISOString())
    expect(draft.pending.value).toBeNull()
    expect(storage.data[KEY]).toBeUndefined()

    // 服务端更早 → 提示恢复
    draft.save({ title: 'x' })
    draft.check(new Date(Date.parse(savedAt) - 60_000).toISOString())
    expect(draft.pending.value).not.toBeNull()
  })

  it('服务端没有时间戳时一律提示恢复（新文章）', () => {
    const storage = memoryStorage()
    const draft = useLocalDraft<{ title: string }>(() => KEY, storage)
    draft.save({ title: 'x' })

    draft.check(null)

    expect(draft.pending.value).not.toBeNull()
  })

  it('数据损坏时当作没有草稿，而不是抛错', () => {
    const draft = useLocalDraft<{ title: string }>(
      () => KEY,
      memoryStorage({ [KEY]: '{不是 JSON' }),
    )

    expect(() => draft.check('2026-01-01T00:00:00Z')).not.toThrow()
    expect(draft.pending.value).toBeNull()
    expect(draft.take()).toBeNull()
  })

  it('存储不可用（隐私模式）时全部降级为空操作', () => {
    const draft = useLocalDraft<{ title: string }>(() => KEY, null)

    expect(() => draft.save({ title: 'x' })).not.toThrow()
    expect(() => draft.clear()).not.toThrow()
    expect(draft.take()).toBeNull()
    expect(draft.pending.value).toBeNull()
  })

  it('写入失败（配额满）时不抛错', () => {
    const storage: DraftStorage = {
      getItem: () => null,
      setItem: () => {
        throw new Error('QuotaExceededError')
      },
      removeItem: () => {},
    }
    const draft = useLocalDraft<{ title: string }>(() => KEY, storage)

    expect(() => draft.save({ title: 'x' })).not.toThrow()
  })

  it('key 是函数：换文章后读到的是另一份草稿', () => {
    const storage = memoryStorage()
    let id = 1
    const draft = useLocalDraft<{ title: string }>(() => `qingci:post-draft:${id}`, storage)

    draft.save({ title: '第一篇' })
    id = 2
    expect(draft.take()).toBeNull()

    id = 1
    expect(draft.take()).toEqual({ title: '第一篇' })
  })
})
