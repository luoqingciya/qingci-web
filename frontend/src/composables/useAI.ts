/**
 * AI 开关与统一错误处理（规划书 10.3）。
 *
 * 后端 `AI_ENABLED=false` 时所有 AI 端点返回 `32003`。前端据此**隐藏入口**，
 * 而不是让用户点了才发现不能用——那是最差的交互。
 *
 * 状态用模块级单例缓存：一次会话里不会变，没必要每个组件各拉一次；
 * 并发调用共享同一个 in-flight Promise，避免打开页面时连发三次请求。
 */
import { getCurrentInstance, onMounted, onUnmounted, ref, type Ref } from 'vue'

import { ApiError } from '../api/client'
import { aiSummarize, fetchAIStatus } from '../api/workspace'

const enabled = ref(false)
const statusFailed = ref(false)
const loaded = ref(false)
let inflight: Promise<void> | null = null

async function loadStatus(): Promise<void> {
  if (inflight) return inflight
  inflight = (async () => {
    try {
      const data = await fetchAIStatus()
      enabled.value = data.enabled
      loaded.value = true
      statusFailed.value = false
    } catch {
      statusFailed.value = true
      enabled.value = false
    } finally {
      inflight = null
    }
  })()
  return inflight
}

/** 测试用：重置模块级缓存。 */
export function resetAIStatus(): void {
  enabled.value = false
  statusFailed.value = false
  loaded.value = false
  inflight = null
}

/** 判断异常是否为主动取消请求（AbortController）。 */
export function isAbortError(error: unknown): boolean {
  if (!error || typeof error !== 'object') return false
  const candidate = error as { name?: unknown; code?: unknown }
  return (
    candidate.name === 'AbortError' ||
    candidate.name === 'CanceledError' ||
    candidate.code === 'ERR_CANCELED'
  )
}

/** 把 AI 相关错误转成可读文案。 */
export function describeAIError(error: unknown): string {
  if (error instanceof ApiError) {
    if (error.code === 32003) return 'AI 功能未启用，可在后端 .env 里打开 AI_ENABLED'
    if (error.code === 32004) return `AI 服务调用失败：${error.message}`
    return error.message
  }
  return error instanceof Error ? error.message : 'AI 调用失败'
}

export interface UseAIReturn {
  enabled: Ref<boolean>
  statusFailed: Ref<boolean>
  loaded: Ref<boolean>
  ensureStatus: () => Promise<void>
  summarize: (text: string, mode: 'summary' | 'rewrite', signal?: AbortSignal) => Promise<string>
}

export function useAI(): UseAIReturn {
  async function ensureStatus(): Promise<void> {
    if (loaded.value) return
    await loadStatus()
  }

  async function summarize(
    text: string,
    mode: 'summary' | 'rewrite',
    signal?: AbortSignal,
  ): Promise<string> {
    const data = await aiSummarize(text, mode, { signal })
    return data.result
  }

  if (getCurrentInstance()) {
    onMounted(() => window.addEventListener('online', ensureStatus))
    onUnmounted(() => window.removeEventListener('online', ensureStatus))
  }
  return { enabled, loaded, statusFailed, ensureStatus, summarize }
}
