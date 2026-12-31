import type { RouteRecordRaw } from 'vue-router'
import type { ModuleBoolKey } from '../api/platform'
import { resolveArea, type Area } from '../utils/nav'
import { adminRoutes } from './admin'

declare module 'vue-router' {
  interface RouteMeta {
    access?: 'admin' | 'login' | 'setup'
    platformModule?: ModuleBoolKey
    indexable?: boolean
    restoreList?: boolean
    hideBackground?: boolean
  }
}

const notFound = () => import('../views/error/NotFoundView.vue')
const archive = () => import('../views/blog/ArchiveView.vue')
const blogList = { platformModule: 'enable_blog', indexable: true, restoreList: true } as const
const exam = { hideBackground: true } as const

// 公开页面默认不收录。只有显式标记的页面才生成 canonical 和分享卡片。
const routes: Record<Area, RouteRecordRaw[]> = {
  home: [
    { path: '/', name: 'home', component: () => import('../views/home/HomeView.vue'), meta: { indexable: true } },
    { path: '/2027', name: 'new-year', component: () => import('../views/new-year/NewYearView.vue'),
      meta: { hideBackground: true } },
    { path: '/portal', name: 'portal', component: () => import('../views/home/PortalView.vue'),
      meta: { platformModule: 'enable_portal', indexable: true } },
    { path: '/chat', name: 'ai-chat', component: () => import('../views/tools/AiChatView.vue') },
    { path: '/cube', name: 'cube', component: () => import('../views/tools/CubeView.vue'),
      meta: { platformModule: 'enable_tools', indexable: true } },
    { path: '/p/:slug', name: 'paste-public', component: () => import('../views/tools/PastePublicView.vue') },
    { path: '/d/:token', name: 'drop-public', component: () => import('../views/tools/DropPublicView.vue') },
    { path: '/about', name: 'about', component: () => import('../views/home/AboutView.vue'), meta: { indexable: true } },
    { path: '/:pathMatch(.*)*', name: 'not-found', component: notFound },
  ],
  blog: [
    { path: '/', name: 'blog', component: () => import('../views/blog/BlogListView.vue'), meta: blogList },
    { path: '/archive', name: 'blog-archive', component: archive, meta: blogList },
    { path: '/archive/:year', name: 'blog-archive-year', component: archive, meta: blogList },
    { path: '/search', name: 'blog-search', component: () => import('../views/blog/SearchView.vue'),
      meta: { platformModule: 'enable_blog', restoreList: true } },
    { path: '/:slug', name: 'blog-post', component: () => import('../views/blog/BlogDetailView.vue'),
      meta: { platformModule: 'enable_blog', indexable: true } },
    { path: '/:pathMatch(.*)*', name: 'blog-not-found', component: notFound },
  ],
  share: [
    { path: '/', name: 'share', component: () => import('../views/share/ShareTimelineView.vue'),
      meta: { platformModule: 'enable_share', indexable: true } },
    { path: '/moment/:id', name: 'share-moment', component: () => import('../views/share/ShareTimelineView.vue'),
      meta: { platformModule: 'enable_share', indexable: true } },
    { path: '/:pathMatch(.*)*', name: 'share-not-found', component: notFound },
  ],
  // 保留已发出的考试、剪贴板和文件链接的访问语义，由对应接口校验凭据。
  exam: [
    { path: '/', name: 'exam-root', component: notFound },
    { path: '/wrongbook', name: 'exam-wrongbook', component: () => import('../views/exam/WrongBookView.vue'), meta: exam },
    { path: '/:token', name: 'exam-take', component: () => import('../views/exam/ExamTakeView.vue'), meta: exam },
    { path: '/:pathMatch(.*)*', name: 'exam-not-found', component: notFound },
  ],
  admin: adminRoutes,
}

export function productionRoutes(hostname: string): RouteRecordRaw[] {
  return routes[resolveArea(hostname)]
}

export function devRoutes(): RouteRecordRaw[] {
  return [
    ...routes.home,
    ...(['blog', 'share', 'admin', 'exam'] as const).flatMap(area =>
      routes[area].map(route => ({
        ...route,
        path: '/' + area + (route.path === '/' ? '' : route.path),
      })),
    ),
    { path: '/_probe', name: 'dev-probe', component: () => import('../views/_dev/InteractionProbeView.vue') },
  ]
}
