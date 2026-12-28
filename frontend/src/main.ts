import { createApp } from 'vue'
import { createPinia } from 'pinia'

import App from './App.vue'
import { onSessionInvalid } from './api/client'
import { router } from './router'
import { loginRedirect } from './router/access'
import { useAuthStore } from './stores/auth'
import './styles/global.css'
import './styles/public.css'

const pinia = createPinia()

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
