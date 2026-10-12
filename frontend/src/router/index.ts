/**
 * 路由分发（规划书 13.2）。
 *
 * 本地：按路径前缀，便于单端口调试。
 * 生产：按 window.location.hostname 决定当前子域名该挂哪一组路由，
 *       因此同一个构建产物可以服务所有子域名。
 *
 * P2 只实现首页与关于页；blog / share / admin / exam 先挂占位视图，
 * 后续阶段替换为真实视图即可，路由结构无需改动。
 */

import { createRouter, createWebHistory, type RouteRecordRaw } from 'vue-router'

import HomeView from '../views/home/HomeView.vue'
import { resolveArea } from '../utils/nav'

const AboutView = () => import('../views/home/AboutView.vue')
const NotFoundView = () => import('../views/error/NotFoundView.vue')
const PlaceholderView = () => import('../views/common/PlaceholderView.vue')

const HOME_ROUTES: RouteRecordRaw[] = [
  { path: '/', name: 'home', component: HomeView },
  { path: '/about', name: 'about', component: AboutView },
  { path: '/:pathMatch(.*)*', name: 'not-found', component: NotFoundView },
]

function devRoutes(): RouteRecordRaw[] {
  return [
    ...HOME_ROUTES,
    { path: '/blog', name: 'blog', component: PlaceholderView, meta: { area: '博客' } },
    { path: '/share', name: 'share', component: PlaceholderView, meta: { area: '生活分享' } },
    { path: '/admin', name: 'admin', component: PlaceholderView, meta: { area: '后台' } },
    { path: '/exam/:token', name: 'exam', component: PlaceholderView, meta: { area: '考试' } },
  ]
}

function prodRoutes(): RouteRecordRaw[] {
  const area = resolveArea(window.location.hostname)

  if (area === 'blog' || area === 'share' || area === 'admin') {
    const label = { blog: '博客', share: '生活分享', admin: '后台' }[area]
    return [
      { path: '/:pathMatch(.*)*', name: area, component: PlaceholderView, meta: { area: label } },
    ]
  }
  if (area === 'exam') {
    return [
      {
        path: '/:pathMatch(.*)*',
        name: 'exam',
        component: PlaceholderView,
        meta: { area: '考试' },
      },
    ]
  }
  return HOME_ROUTES
}

export function buildRoutes(): RouteRecordRaw[] {
  return import.meta.env.DEV ? devRoutes() : prodRoutes()
}

export const router = createRouter({
  history: createWebHistory(),
  routes: buildRoutes(),
  scrollBehavior: () => ({ top: 0 }),
})
