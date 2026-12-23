import { createApp } from 'vue'
import { createPinia } from 'pinia'

import App from './App.vue'
import { onSessionInvalid } from './api/client'
import { router } from './router'
import { useAuthStore } from './stores/auth'
import './styles/global.css'
import './styles/public.css'

const pinia = createPinia()

createApp(App).use(pinia).use(router).mount('#app')

/**
 * 会话失效的全局兜底：任一接口返回 20000 / 20006 时清掉本地登录态并回登录页。
 *
 * 没有这一层时，后台页面只是一直弹「未登录」的错误 Toast，用户不知道该做什么；
 * 而路由守卫只在**导航时**跑，停在页面上的过期会话永远不会被发现。
 *
 * 并发请求会同时失败，这里用 `redirecting` 去重，避免连推多次导航。
 */
let redirecting = false
onSessionInvalid(() => {
  const auth = useAuthStore(pinia)
  auth.markSessionExpired()
  // 只有后台区域才有登录页：公开页（博客 / 分享 / 考试）不该被打断
  if (!router.hasRoute('admin-login') || redirecting) return
  const current = router.currentRoute.value
  if (current.name === 'admin-login' || current.name === 'admin-setup') return
  redirecting = true
  void router
    .replace({ name: 'admin-login', query: { redirect: current.fullPath } })
    .finally(() => {
      redirecting = false
    })
})
