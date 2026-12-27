/**
 * 路由分发（规划书 13.2）。
 *
 * 本地：按路径前缀，便于单端口调试。
 * 生产：按 window.location.hostname 决定当前子域名该挂哪一组路由，
 *       因此同一个构建产物可以服务所有子域名。
 *
 * 后台区域带登录守卫（规划书 13.2「admin 含 auth 守卫」）：
 * 未初始化 → /setup；未登录 → /login；已登录访问登录/初始化页 → 回后台首页。
 */

import { createRouter, createWebHistory, type RouteRecordRaw } from 'vue-router'

// 与其它视图一致走动态 import：生产模式按子域名只挂一组路由，
// 若静态导入，admin/blog/exam 用户的 entry chunk 会白白背上整个首页组件。
const HomeView = () => import('../views/home/HomeView.vue')
import { useAuthStore } from '../stores/auth'
import { resolveArea } from '../utils/nav'

const AboutView = () => import('../views/home/AboutView.vue')
const PortalView = () => import('../views/home/PortalView.vue')
const CubeView = () => import('../views/tools/CubeView.vue')
const PastePublicView = () => import('../views/tools/PastePublicView.vue')
const DropPublicView = () => import('../views/tools/DropPublicView.vue')
const BlogListView = () => import('../views/blog/BlogListView.vue')
const BlogDetailView = () => import('../views/blog/BlogDetailView.vue')
const ArchiveView = () => import('../views/blog/ArchiveView.vue')
const SearchView = () => import('../views/blog/SearchView.vue')
const ShareTimelineView = () => import('../views/share/ShareTimelineView.vue')
const LoginView = () => import('../views/auth/LoginView.vue')
const SetupView = () => import('../views/auth/SetupView.vue')
const AdminPostListView = () => import('../views/admin/AdminPostListView.vue')
const AdminPostEditView = () => import('../views/admin/AdminPostEditView.vue')
const AdminTaxonomyView = () => import('../views/admin/AdminTaxonomyView.vue')
const AdminShareListView = () => import('../views/admin/AdminShareListView.vue')
const AdminShareComposeView = () => import('../views/admin/AdminShareComposeView.vue')
const AdminDashboardView = () => import('../views/admin/AdminDashboardView.vue')
const AdminTodosView = () => import('../views/admin/AdminTodosView.vue')
const AdminNotesView = () => import('../views/admin/AdminNotesView.vue')
const AdminFilesView = () => import('../views/admin/AdminFilesView.vue')
const AdminShellView = () => import('../views/admin/AdminShellView.vue')
const AdminBackupView = () => import('../views/admin/AdminBackupView.vue')
const AdminGitBackupView = () => import('../views/admin/AdminGitBackupView.vue')
const AdminServerView = () => import('../views/admin/AdminServerView.vue')
const AdminCertsView = () => import('../views/admin/AdminCertsView.vue')
const AdminPortalView = () => import('../views/admin/AdminPortalView.vue')
const AdminSitesView = () => import('../views/admin/AdminSitesView.vue')
const AdminToolsView = () => import('../views/admin/AdminToolsView.vue')
const AdminOpsView = () => import('../views/admin/AdminOpsView.vue')
const AdminSecurityView = () => import('../views/admin/AdminSecurityView.vue')
const AdminSettingsView = () => import('../views/admin/AdminSettingsView.vue')
const AdminExamListView = () => import('../views/admin/AdminExamListView.vue')
const AdminExamDetailView = () => import('../views/admin/AdminExamDetailView.vue')
const AdminExamParticipantsView = () =>
  import('../views/admin/AdminExamParticipantsView.vue')
const AdminExamSubmissionsView = () =>
  import('../views/admin/AdminExamSubmissionsView.vue')
const AdminExamMonitorView = () => import('../views/admin/AdminExamMonitorView.vue')
const AdminExamStatsView = () => import('../views/admin/AdminExamStatsView.vue')
const AdminExamExportView = () => import('../views/admin/AdminExamExportView.vue')
const AdminExamReportView = () => import('../views/admin/AdminExamReportView.vue')
const ExamTakeView = () => import('../views/exam/ExamTakeView.vue')
const WrongBookView = () => import('../views/exam/WrongBookView.vue')
const NotFoundView = () => import('../views/error/NotFoundView.vue')

const HOME_ROUTES: RouteRecordRaw[] = [
  { path: '/', name: 'home', component: HomeView },
  { path: '/portal', name: 'portal', component: PortalView },
  { path: '/cube', name: 'cube', component: CubeView },
  { path: '/p/:slug', name: 'paste-public', component: PastePublicView },
  { path: '/d/:token', name: 'drop-public', component: DropPublicView },
  { path: '/about', name: 'about', component: AboutView },
  { path: '/:pathMatch(.*)*', name: 'not-found', component: NotFoundView },
]

/** 博客板块：列表、归档、搜索、详情（详情放最后，避免吞掉静态路径）。 */
const BLOG_ROUTES: RouteRecordRaw[] = [
  { path: '/', name: 'blog', component: BlogListView },
  { path: '/archive', name: 'blog-archive', component: ArchiveView },
  { path: '/archive/:year', name: 'blog-archive-year', component: ArchiveView },
  // 必须排在 /:slug 之前，否则会被详情页的 slug 通配吞掉
  { path: '/search', name: 'blog-search', component: SearchView },
  { path: '/:slug', name: 'blog-post', component: BlogDetailView },
  { path: '/:pathMatch(.*)*', name: 'blog-not-found', component: NotFoundView },
]

/** 考试板块：考生凭 token 访问，无需登录。刷题与考试在 ExamTakeView 内按 mode 分流。 */
const EXAM_ROUTES: RouteRecordRaw[] = [
  { path: '/', name: 'exam-root', component: NotFoundView },
  // 必须排在 `/:token` **之前**：Vue Router 按注册顺序匹配，否则 wrongbook 会被
  // 当成一个 token 传进 ExamTakeView
  { path: '/wrongbook', name: 'exam-wrongbook', component: WrongBookView },
  { path: '/:token', name: 'exam-take', component: ExamTakeView },
  // 多段路径（/a/b）不会被 /:token 匹配，没有这条会白屏
  { path: '/:pathMatch(.*)*', name: 'exam-not-found', component: NotFoundView },
]

/** 生活分享板块：单页时间线。 */
const SHARE_ROUTES: RouteRecordRaw[] = [
  { path: '/', name: 'share', component: ShareTimelineView },
  { path: '/:pathMatch(.*)*', name: 'share-not-found', component: NotFoundView },
]

/** 后台板块。`public` 标记的是无需登录的入口页。 */
const ADMIN_ROUTES: RouteRecordRaw[] = [
  // 规划书 10.4：登录后进入仪表盘
  { path: '/', redirect: { name: 'admin-dashboard' } },
  {
    path: '/dashboard',
    name: 'admin-dashboard',
    component: AdminDashboardView,
    meta: { requiresAuth: true },
  },
  { path: '/login', name: 'admin-login', component: LoginView, meta: { public: true } },
  { path: '/setup', name: 'admin-setup', component: SetupView, meta: { public: true } },
  {
    path: '/settings',
    name: 'admin-settings',
    component: AdminSettingsView,
    meta: { requiresAuth: true },
  },
  {
    path: '/security',
    name: 'admin-security',
    component: AdminSecurityView,
    meta: { requiresAuth: true },
  },
  {
    path: '/posts',
    name: 'admin-posts',
    component: AdminPostListView,
    meta: { requiresAuth: true },
  },
  {
    path: '/posts/new',
    name: 'admin-post-new',
    component: AdminPostEditView,
    meta: { requiresAuth: true },
  },
  {
    path: '/posts/:id',
    name: 'admin-post-edit',
    component: AdminPostEditView,
    meta: { requiresAuth: true },
  },
  {
    path: '/taxonomy',
    name: 'admin-taxonomy',
    component: AdminTaxonomyView,
    meta: { requiresAuth: true },
  },
  {
    path: '/shares',
    name: 'admin-shares',
    component: AdminShareListView,
    meta: { requiresAuth: true },
  },
  {
    path: '/shares/new',
    name: 'admin-share-new',
    component: AdminShareComposeView,
    meta: { requiresAuth: true },
  },
  {
    path: '/shares/:id',
    name: 'admin-share-edit',
    component: AdminShareComposeView,
    meta: { requiresAuth: true },
  },
  {
    path: '/todos',
    name: 'admin-todos',
    component: AdminTodosView,
    meta: { requiresAuth: true },
  },
  {
    path: '/notes',
    name: 'admin-notes',
    component: AdminNotesView,
    meta: { requiresAuth: true },
  },
  {
    path: '/server',
    name: 'admin-server',
    component: AdminServerView,
    meta: { requiresAuth: true },
  },
  {
    path: '/certs',
    name: 'admin-certs',
    component: AdminCertsView,
    meta: { requiresAuth: true },
  },
  {
    path: '/portal',
    name: 'admin-portal',
    component: AdminPortalView,
    meta: { requiresAuth: true },
  },
  {
    path: '/sites',
    name: 'admin-sites',
    component: AdminSitesView,
    meta: { requiresAuth: true },
  },
  {
    path: '/tools',
    name: 'admin-tools',
    component: AdminToolsView,
    meta: { requiresAuth: true },
  },
  {
    path: '/ops',
    name: 'admin-ops',
    component: AdminOpsView,
    meta: { requiresAuth: true },
  },
  {
    path: '/files',
    name: 'admin-files',
    component: AdminFilesView,
    meta: { requiresAuth: true },
  },
  {
    path: '/shell',
    name: 'admin-shell',
    component: AdminShellView,
    meta: { requiresAuth: true },
  },
  {
    path: '/backup',
    name: 'admin-backup',
    component: AdminBackupView,
    meta: { requiresAuth: true },
  },
  {
    path: '/git-backup',
    name: 'admin-git-backup',
    component: AdminGitBackupView,
    meta: { requiresAuth: true },
  },
  {
    path: '/exams',
    name: 'admin-exams',
    component: AdminExamListView,
    meta: { requiresAuth: true },
  },
  {
    path: '/exams/:id',
    name: 'admin-exam-detail',
    component: AdminExamDetailView,
    meta: { requiresAuth: true },
  },
  {
    path: '/exams/:id/participants',
    name: 'admin-exam-participants',
    component: AdminExamParticipantsView,
    meta: { requiresAuth: true },
  },
  {
    path: '/exams/:id/submissions',
    name: 'admin-exam-submissions',
    component: AdminExamSubmissionsView,
    meta: { requiresAuth: true },
  },
  {
    path: '/exams/:id/monitor',
    name: 'admin-exam-monitor',
    component: AdminExamMonitorView,
    meta: { requiresAuth: true },
  },
  {
    path: '/exams/:id/stats',
    name: 'admin-exam-stats',
    component: AdminExamStatsView,
    meta: { requiresAuth: true },
  },
  {
    path: '/exams/:id/export',
    name: 'admin-exam-export',
    component: AdminExamExportView,
    meta: { requiresAuth: true },
  },
  {
    path: '/exams/:id/report/:sid',
    name: 'admin-exam-report',
    component: AdminExamReportView,
    meta: { requiresAuth: true },
  },
  // 后台的非法路径同样要有兜底，否则生产环境直接白屏
  { path: '/:pathMatch(.*)*', name: 'admin-not-found', component: NotFoundView },
]

function withPrefix(prefix: string, routes: RouteRecordRaw[]): RouteRecordRaw[] {
  return routes.map((route) => ({
    ...route,
    path: route.path === '/' ? prefix : `${prefix}${route.path}`,
  }))
}

function devRoutes(): RouteRecordRaw[] {
  return [
    // 交互组件演练页：**仅开发环境**，供 _smoke/probe_interactions.mjs 实测用。
    //
    // **必须排在 HOME_ROUTES 之前**：HOME_ROUTES 末尾有一条
    // `/:pathMatch(.*)*` 通配，Vue Router 按注册顺序匹配，
    // 通配先注册就会把这条路径吃掉，页面变成 404。
    {
      path: '/_probe',
      name: 'dev-probe',
      component: () => import('../views/_dev/InteractionProbeView.vue'),
    },
    ...HOME_ROUTES,
    ...withPrefix('/blog', BLOG_ROUTES),
    ...withPrefix('/share', SHARE_ROUTES),
    ...withPrefix('/admin', ADMIN_ROUTES),
    ...withPrefix('/exam', EXAM_ROUTES),
  ]
}

function prodRoutes(): RouteRecordRaw[] {
  const area = resolveArea(window.location.hostname)

  if (area === 'blog') return BLOG_ROUTES
  if (area === 'share') return SHARE_ROUTES
  if (area === 'admin') return ADMIN_ROUTES
  if (area === 'exam') return EXAM_ROUTES
  return HOME_ROUTES
}

export function buildRoutes(): RouteRecordRaw[] {
  return import.meta.env.DEV ? devRoutes() : prodRoutes()
}

export const router = createRouter({
  history: createWebHistory(),
  routes: buildRoutes(),
  scrollBehavior: (to, _from, savedPosition) => {
    // 浏览器前进/后退要回到原来的位置，否则长列表每次都要重新滚
    // out-in 切换时旧文章还在，列表也尚未加载。等目标列表渲染后再恢复滚动。
    if (savedPosition && savedPosition.top > 0 && ['blog', 'blog-search', 'blog-archive', 'blog-archive-year',
      'admin-posts','admin-shares','admin-todos','admin-notes','admin-portal','admin-sites'].includes(String(to.name))) {
      return new Promise<typeof savedPosition | false>(resolve => {
        const observer = new MutationObserver(check)
        const timer = window.setTimeout(() => finish(false), 8000)
        function finish(ready: boolean) {
          observer.disconnect()
          window.clearTimeout(timer)
          resolve(ready && savedPosition ? savedPosition : false)
        }
        function check() {
          if (router.currentRoute.value !== to) finish(false)
          else if (document.querySelector('[data-list-ready="true"]')) finish(true)
        }
        observer.observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ['data-list-ready'] })
        check()
      })
    }
    if (savedPosition) return savedPosition
    if (to.hash) {
      const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches
      // top 让标题不被吸顶导航遮住（与 global.css 的 scroll-margin-top 一致）
      return { el: to.hash, top: 88, behavior: reduced ? 'auto' : 'smooth' }
    }
    return { top: 0 }
  },
})

router.beforeEach(async (to) => {
  const inAdminArea = to.matched.some(
    (record) => record.meta.requiresAuth || record.meta.public,
  )
  if (!inAdminArea) return true

  const auth = useAuthStore()
  try {
    await auth.ensureLoaded()
  } catch {
    // 后端不可用时不要卡死在守卫里。但**不能**因为「查不到登录态」就放行进后台：
    // 那等于把 requiresAuth 变成 fail-open。公开页（登录/初始化）照常渲染，
    // 需要登录的页面统一退回登录页。
    return to.meta.public ? true : { name: 'admin-login', query: { redirect: to.fullPath } }
  }

  if (!auth.initialized) {
    return to.name === 'admin-setup' ? true : { name: 'admin-setup' }
  }
  if (to.name === 'admin-setup') {
    // 账号已建但还没绑 Passkey：向导停在第二步。
    // 仅当**已登录**时放行到 /setup 续接第二步；未登录时先去登录页拿会话
    // 再跳回 /setup，否则第二步的 passkey/register/begin 会直接 401。
    if (!auth.hasPasskey) {
      return auth.isAuthenticated
        ? true
        : { name: 'admin-login', query: { redirect: to.fullPath } }
    }
    // 初始化完成，入口不再可用
    return auth.isAuthenticated ? { name: 'admin-dashboard' } : { name: 'admin-login' }
  }
  if (to.meta.public) {
    return auth.isAuthenticated ? { name: 'admin-dashboard' } : true
  }
  if (!auth.isAuthenticated) {
    return { name: 'admin-login', query: { redirect: to.fullPath } }
  }
  return true
})
