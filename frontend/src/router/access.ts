import type { RouteLocationNormalized, Router } from 'vue-router'
import { useAuthStore } from '../stores/auth'

type Destination = Pick<RouteLocationNormalized, 'meta' | 'fullPath'>

export function loginRedirect(to: Destination) {
  return { name: 'admin-login', query: { redirect: to.fullPath } }
}

// 仅允许回到已注册的后台业务页或继续绑定 Passkey，保留查询参数和锚点。
export function afterLogin(router: Router, target: unknown) {
  const fallback = { name: 'admin-dashboard' }
  if (typeof target !== 'string' || !target.startsWith('/') || target.startsWith('//') ||
      target.includes('\\') || target.trim() !== target) return fallback
  const { meta } = router.resolve(target)
  return meta.access === 'admin' || meta.access === 'setup' ? target : fallback
}

export async function checkAccess(to: Destination) {
  const { access } = to.meta
  if (!access) return true

  const auth = useAuthStore()
  try {
    await auth.ensureLoaded()
  } catch {
    // 网关不可用时保留登录和初始化入口，业务页仍需有效会话。
    return access === 'admin' ? loginRedirect(to) : true
  }
  if (!auth.initialized) return access === 'setup' ? true : { name: 'admin-setup' }

  if (access === 'setup') {
    if (!auth.hasPasskey) return auth.isAuthenticated ? true : loginRedirect(to)
    return { name: auth.isAuthenticated ? 'admin-dashboard' : 'admin-login' }
  }
  if (access === 'login') return auth.isAuthenticated ? { name: 'admin-dashboard' } : true
  return auth.isAuthenticated ? true : loginRedirect(to)
}
