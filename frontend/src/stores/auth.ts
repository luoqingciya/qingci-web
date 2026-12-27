/** 认证状态（当前账号、是否已初始化、第二因子中间态）。 */
import { defineStore } from 'pinia'
import { computed, ref } from 'vue'

import {
  fetchMe,
  fetchSetupStatus,
  logout as logoutApi,
} from '../api/auth'
import { ApiError } from '../api/client'
import type { SessionUser } from '../api/types'

/** 未登录时后端返回的业务码。 */
const UNAUTHENTICATED = 20000
/** 会话过期（Cookie 有效但记录已被清理 / 超期）。 */
const SESSION_EXPIRED = 20006

export const useAuthStore = defineStore('auth', () => {
  const user = ref<SessionUser | null>(null)
  const initialized = ref(false)
  /** 是否已注册过 Passkey（用于「向导停在第二步」时的续做判断） */
  const hasPasskey = ref(false)
  /** 是否已经向后端确认过一次状态，避免每个路由都重复请求。 */
  const loaded = ref(false)
  /** 进行中的首次加载（并发去重用）。 */
  let pendingLoad: Promise<void> | null = null
  let sessionVersion = 0
  /** Passkey 已通过、等待第二因子时的短期令牌。 */
  const pendingToken = ref<string | null>(null)

  const isAuthenticated = computed(() => user.value !== null)

  /** 拉取当前账号；未登录时置空而不抛错。 */
  async function refreshUser(): Promise<SessionUser | null> {
    const version = sessionVersion
    try {
      const current = await fetchMe()
      if (sessionVersion === version) user.value = current
    } catch (error) {
      if (sessionVersion !== version) return user.value
      // 20000 未登录 / 20006 会话过期：都表示「当前没有有效身份」
      if (error instanceof ApiError && [UNAUTHENTICATED, SESSION_EXPIRED].includes(error.code)) {
        if (user.value) markSessionExpired()
      } else {
        throw error
      }
    }
    return user.value
  }

  /** 首次进入后台区域时确认初始化状态与登录状态。 */
  async function ensureLoaded(force = false): Promise<void> {
    if (loaded.value && !force) return
    // 并发去重：守卫与页面同时触发时只发一轮请求，否则冷启动会重复打两次 setup+me
    if (pendingLoad && !force) return pendingLoad
    const version = sessionVersion
    const request = (async () => {
      const status = await fetchSetupStatus()
      if (sessionVersion !== version) return
      initialized.value = status.initialized
      hasPasskey.value = status.has_passkey
      if (status.initialized) {
        await refreshUser()
      } else {
        user.value = null
      }
      loaded.value = true
    })()
    pendingLoad = request
    try {
      await request
    } finally {
      if (pendingLoad === request) pendingLoad = null
    }
  }

  /**
   * 全局会话失效（接口返回 20000 / 20006）时清空本地登录态。
   *
   * 不清 ``initialized``：账号体系还在，只是这台设备上的会话没了。
   */
  function markSessionExpired(): void {
    // 退出后旧的 setup/me 请求仍可能返回，不能恢复已失效的界面状态。
    sessionVersion++
    pendingLoad = null
    user.value = null
    pendingToken.value = null
    loaded.value = true
  }

  function setPendingToken(token: string | null): void {
    pendingToken.value = token
  }

  /** 第二因子校验通过后调用，刷新账号并清掉中间态。 */
  async function completeSecondFactor(): Promise<void> {
    pendingToken.value = null
    await refreshUser()
  }

  /** 初始化完成后（账号已创建且会话已签发）同步状态。 */
  async function markInitialized(): Promise<void> {
    initialized.value = true
    loaded.value = true
    await refreshUser()
  }

  /** 注册好第一枚 Passkey 后调用：让路由守卫知道向导已完成。 */
  function markPasskeyRegistered(): void {
    hasPasskey.value = true
  }

  async function logout(): Promise<void> {
    try {
      await logoutApi()
    } finally {
      markSessionExpired()
    }
  }

  return {
    user,
    initialized,
    hasPasskey,
    loaded,
    pendingToken,
    isAuthenticated,
    ensureLoaded,
    refreshUser,
    markSessionExpired,
    setPendingToken,
    completeSecondFactor,
    markInitialized,
    markPasskeyRegistered,
    logout,
  }
})
