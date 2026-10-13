/**
 * 本地草稿（规划书 8.4）：编辑页每 30 秒把未保存的内容写进 `localStorage`，
 * 防网络中断丢失。
 *
 * 抽成 composable 有两个理由：
 * 1. 这段逻辑有四处（写、清、查、取）且都要处理「隐私模式 / 配额满 / 数据损坏」，
 *    散在 700 行的视图里没人会注意到它们其实是一件事；
 * 2. 它能脱离 DOM 单测——`storage` 可注入，不必引入 jsdom。
 *
 * **注意**：本地草稿只是「防丢」，不是「离线编辑」。恢复后仍然要显式保存到服务端。
 */
import { ref, type Ref } from 'vue'

/** 允许注入的存储接口（`localStorage` 在隐私模式下可能抛异常）。 */
export interface DraftStorage {
  getItem(key: string): string | null
  setItem(key: string, value: string): void
  removeItem(key: string): void
}

export interface UseLocalDraftReturn<T> {
  /** 存在且比服务端更新的本地草稿的保存时间；没有则为 null */
  pending: Ref<string | null>
  /** 写入本地（内容未改动时调用方应自行跳过，这里不做判断） */
  save: (data: T) => void
  /** 清除本地草稿 */
  clear: () => void
  /** 检查是否存在「比服务端更新」的本地草稿，结果写进 `pending` */
  check: (serverUpdatedAt: string | null) => void
  /** 取出本地草稿的数据并清除；没有则返回 null */
  take: () => T | null
}

interface StoredShape<T> {
  savedAt?: string
  form?: T
}

export function useLocalDraft<T>(
  key: () => string,
  storage: DraftStorage | null = typeof localStorage === 'undefined' ? null : localStorage,
): UseLocalDraftReturn<T> {
  const pending = ref<string | null>(null)

  function read(): StoredShape<T> | null {
    if (!storage) return null
    try {
      const raw = storage.getItem(key())
      if (!raw) return null
      const parsed: unknown = JSON.parse(raw)
      if (typeof parsed !== 'object' || parsed === null) return null
      return parsed as StoredShape<T>
    } catch {
      // 数据损坏或存储不可用：当作没有草稿，不影响正常编辑
      return null
    }
  }

  function save(data: T): void {
    if (!storage) return
    try {
      storage.setItem(key(), JSON.stringify({ form: data, savedAt: new Date().toISOString() }))
    } catch {
      // 配额满 / 隐私模式：忽略。本地草稿是尽力而为的兜底，不该阻断编辑
    }
  }

  function clear(): void {
    pending.value = null
    if (!storage) return
    try {
      storage.removeItem(key())
    } catch {
      /* 同上 */
    }
  }

  function check(serverUpdatedAt: string | null): void {
    const stored = read()
    if (!stored?.savedAt) return
    // 本地不比服务端新就没有恢复的意义，顺手清掉，免得下次又提示
    if (serverUpdatedAt && new Date(stored.savedAt) <= new Date(serverUpdatedAt)) {
      clear()
      return
    }
    pending.value = stored.savedAt
  }

  function take(): T | null {
    const stored = read()
    clear()
    return stored?.form ?? null
  }

  return { pending, save, clear, check, take }
}
