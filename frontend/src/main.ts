import { createApp } from 'vue'
import { createPinia } from 'pinia'

import App from './App.vue'
import { onSessionInvalid } from './api/client'
import { notifyAssetFailure } from './composables/useToast'
import { router } from './router'
import { loginRedirect } from './router/access'
import { useAuthStore } from './stores/auth'
import './styles/global.css'
import './styles/public.css'

const pinia = createPinia()

// 切换版本后已打开的页面可能仍引用旧资源。保留编辑与答题现场，由用户主动刷新。
window.addEventListener('vite:preloadError', notifyAssetFailure)

createApp(App).use(pinia).use(router).mount('#app')

// 并发请求可能同时报告会话失效，只发起一次登录跳转。
let redirecting = false
onSessionInvalid(() => {
  const current = router.currentRoute.value
  const auth = useAuthStore(pinia)
  if (auth.isAuthenticated) auth.markSessionExpired()
  // 本地单端口同时挂载前后台。公开页保留当前位置，也不提前标记初始化已完成。
  if (redirecting || current.meta.access !== 'admin') return
  redirecting = true
  void router
    .replace(loginRedirect(current))
    .finally(() => {
      redirecting = false
    })
})

if (import.meta.env.PROD && navigator.doNotTrack !== '1') {
  void router.isReady().then(() => {
    if (router.currentRoute.value.meta.indexable !== true) return
    void import('./utils/vitals').then(m => m.collectVitals()).catch(() => {})
  })
}
