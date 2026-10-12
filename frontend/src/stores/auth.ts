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

export const useAuthStore = defineStore('auth', () => {
  const user = ref<SessionUser | null>(null)
  const initialized = ref(false)
  /** 是否已经向后端确认过一次状态，避免每个路由都重复请求。 */
  const loaded = ref(false)
  /** Passkey 已通过、等待第二因子时的短期令牌。 */
  const pendingToken = ref<string | null>(null)

  const isAuthenticated = computed(() => user.value !== null)

  /** 拉取当前账号；未登录时置空而不抛错。 */
  async function refreshUser(): Promise<SessionUser | null> {
    try {
      user.value = await fetchMe()
    } catch (error) {
      if (error instanceof ApiError && error.code === UNAUTHENTICATED) {
        user.value = null
      } else {
        throw error
      }
    }
    return user.value
  }

  /** 首次进入后台区域时确认初始化状态与登录状态。 */
  async function ensureLoaded(force = false): Promise<void> {
    if (loaded.value && !force) return
    const status = await fetchSetupStatus()
    initialized.value = status.initialized
    if (status.initialized) {
      await refreshUser()
    } else {
      user.value = null
    }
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

  async function logout(): Promise<void> {
    try {
      await logoutApi()
    } finally {
      user.value = null
      pendingToken.value = null
    }
  }

  return {
    user,
    initialized,
    loaded,
    pendingToken,
    isAuthenticated,
    ensureLoaded,
    refreshUser,
    setPendingToken,
    completeSecondFactor,
    markInitialized,
    logout,
  }
})
