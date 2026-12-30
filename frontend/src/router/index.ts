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
  if ((to.name === 'admin-certs' && to.query.tab === 'redirects') || (to.name === 'admin-tools' && to.query.tab === 'links')) {
    return { name: 'admin-links', query: to.query, hash: to.hash, replace: true }
  }
  const legacy = legacyToolUrl(to.fullPath)
  if (!legacy) return checkAccess(to)
  window.location.replace(legacy)
  return false
})
