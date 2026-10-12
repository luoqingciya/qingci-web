/**
 * 路由分发（规划书 13.2）。
 *
 * 本地：按路径前缀，便于单端口调试。
 * 生产：按 window.location.hostname 决定当前子域名该挂哪一组路由，
 *       因此同一个构建产物可以服务所有子域名。
 *
 * P3 已实现首页、关于、博客（列表/详情/归档）与后台文章编辑器；
 * share / exam 仍为占位视图。
 */

import { createRouter, createWebHistory, type RouteRecordRaw } from 'vue-router'

import HomeView from '../views/home/HomeView.vue'
import { resolveArea } from '../utils/nav'

const AboutView = () => import('../views/home/AboutView.vue')
const BlogListView = () => import('../views/blog/BlogListView.vue')
const BlogDetailView = () => import('../views/blog/BlogDetailView.vue')
const ArchiveView = () => import('../views/blog/ArchiveView.vue')
const AdminPostListView = () => import('../views/admin/AdminPostListView.vue')
const AdminPostEditView = () => import('../views/admin/AdminPostEditView.vue')
const NotFoundView = () => import('../views/error/NotFoundView.vue')
const PlaceholderView = () => import('../views/common/PlaceholderView.vue')

const HOME_ROUTES: RouteRecordRaw[] = [
  { path: '/', name: 'home', component: HomeView },
  { path: '/about', name: 'about', component: AboutView },
  { path: '/:pathMatch(.*)*', name: 'not-found', component: NotFoundView },
]

/** 博客板块：列表、归档、详情（详情放最后，避免吞掉静态路径）。 */
const BLOG_ROUTES: RouteRecordRaw[] = [
  { path: '/', name: 'blog', component: BlogListView },
  { path: '/archive', name: 'blog-archive', component: ArchiveView },
  { path: '/archive/:year', name: 'blog-archive-year', component: ArchiveView },
  { path: '/:slug', name: 'blog-post', component: BlogDetailView },
]

/** 后台板块。 */
const ADMIN_ROUTES: RouteRecordRaw[] = [
  { path: '/', name: 'admin-posts', component: AdminPostListView },
  { path: '/posts/new', name: 'admin-post-new', component: AdminPostEditView },
  { path: '/posts/:id', name: 'admin-post-edit', component: AdminPostEditView },
]

function withPrefix(prefix: string, routes: RouteRecordRaw[]): RouteRecordRaw[] {
  return routes.map((route) => ({
    ...route,
    path: route.path === '/' ? prefix : `${prefix}${route.path}`,
  }))
}

function devRoutes(): RouteRecordRaw[] {
  return [
    ...HOME_ROUTES,
    ...withPrefix('/blog', BLOG_ROUTES),
    ...withPrefix('/admin', ADMIN_ROUTES),
    { path: '/share', name: 'share', component: PlaceholderView, meta: { area: '生活分享' } },
    { path: '/exam/:token', name: 'exam', component: PlaceholderView, meta: { area: '考试' } },
  ]
}

function prodRoutes(): RouteRecordRaw[] {
  const area = resolveArea(window.location.hostname)

  if (area === 'blog') return BLOG_ROUTES
  if (area === 'admin') return ADMIN_ROUTES
  if (area === 'share' || area === 'exam') {
    const label = area === 'share' ? '生活分享' : '考试'
    return [
      { path: '/:pathMatch(.*)*', name: area, component: PlaceholderView, meta: { area: label } },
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
