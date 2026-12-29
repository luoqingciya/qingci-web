import { legacyToolUrl } from '../utils/nav'
import { createRouter, createWebHistory, type Router } from 'vue-router'
import { checkAccess } from './access'
import { devRoutes, productionRoutes } from './routes'
import { pageScroll } from './scroll'

export const router: Router = createRouter({
  history: createWebHistory(),
  routes: import.meta.env.DEV ? devRoutes() : productionRoutes(window.location.hostname),
  scrollBehavior: pageScroll(to => router.currentRoute.value === to),
})

router.beforeEach(to => {
  const legacy = legacyToolUrl(to.fullPath)
  if (!legacy) return checkAccess(to)
  window.location.replace(legacy)
  return false
})
