import type { RouteMeta, RouteRecordRaw } from 'vue-router'

// 后台业务页统一要求登录。登录和初始化入口单独声明，404 不挂载后台工作区。
function adminPage(
  path: string,
  name: string,
  component: NonNullable<RouteRecordRaw['component']>,
  options: Pick<RouteMeta, 'restoreList'> = {},
): RouteRecordRaw {
  return { path, name, component, meta: { ...options, access: 'admin' } }
}

export const adminRoutes: RouteRecordRaw[] = [
  { path: '/', redirect: { name: 'admin-dashboard' } },
  { path: '/login', name: 'admin-login', component: () => import('../views/auth/LoginView.vue'), meta: { access: 'login' } },
  { path: '/setup', name: 'admin-setup', component: () => import('../views/auth/SetupView.vue'), meta: { access: 'setup' } },
  adminPage('/dashboard', 'admin-dashboard', () => import('../views/admin/AdminDashboardView.vue')),
  adminPage('/analytics', 'admin-analytics', () => import('../views/admin/AdminAnalyticsView.vue')),
  adminPage('/comments', 'admin-comments', () => import('../views/admin/AdminCommentsView.vue')),
  adminPage('/settings', 'admin-settings', () => import('../views/admin/AdminSettingsView.vue')),
  adminPage('/maintenance', 'admin-maintenance', () => import('../views/admin/AdminMaintenanceView.vue')),
  adminPage('/security', 'admin-security', () => import('../views/admin/AdminSecurityView.vue')),
  adminPage('/posts', 'admin-posts', () => import('../views/admin/AdminPostListView.vue'), { restoreList: true }),
  adminPage('/posts/new', 'admin-post-new', () => import('../views/admin/AdminPostEditView.vue')),
  adminPage('/posts/:id', 'admin-post-edit', () => import('../views/admin/AdminPostEditView.vue')),
  adminPage('/taxonomy', 'admin-taxonomy', () => import('../views/admin/AdminTaxonomyView.vue')),
  adminPage('/shares', 'admin-shares', () => import('../views/admin/AdminShareListView.vue'), { restoreList: true }),
  adminPage('/shares/new', 'admin-share-new', () => import('../views/admin/AdminShareComposeView.vue')),
  adminPage('/shares/:id', 'admin-share-edit', () => import('../views/admin/AdminShareComposeView.vue')),
  adminPage('/todos', 'admin-todos', () => import('../views/admin/AdminTodosView.vue'), { restoreList: true }),
  adminPage('/notes', 'admin-notes', () => import('../views/admin/AdminNotesView.vue'), { restoreList: true }),
  adminPage('/server', 'admin-server', () => import('../views/admin/AdminServerView.vue')),
  adminPage('/certs', 'admin-certs', () => import('../views/admin/AdminCertsView.vue')),
  adminPage('/portal', 'admin-portal', () => import('../views/admin/AdminPortalView.vue'), { restoreList: true }),
  adminPage('/sites', 'admin-sites', () => import('../views/admin/AdminSitesView.vue'), { restoreList: true }),
  adminPage('/links', 'admin-links', () => import('../views/admin/AdminLinksView.vue')),
  adminPage('/tools', 'admin-tools', () => import('../views/admin/AdminToolsView.vue')),
  adminPage('/ops', 'admin-ops', () => import('../views/admin/AdminOpsView.vue')),
  adminPage('/files', 'admin-files', () => import('../views/admin/AdminFilesView.vue')),
  adminPage('/shell', 'admin-shell', () => import('../views/admin/AdminShellView.vue')),
  adminPage('/backup', 'admin-backup', () => import('../views/admin/AdminBackupView.vue')),
  adminPage('/ai-gateway', 'admin-ai-gateway', () => import('../views/admin/AdminAiGatewayView.vue')),
  adminPage('/git-backup', 'admin-git-backup', () => import('../views/admin/AdminGitBackupView.vue')),
  adminPage('/exams', 'admin-exams', () => import('../views/admin/AdminExamListView.vue')),
  adminPage('/exams/:id', 'admin-exam-detail', () => import('../views/admin/AdminExamDetailView.vue')),
  adminPage('/exams/:id/participants', 'admin-exam-participants', () => import('../views/admin/AdminExamParticipantsView.vue')),
  adminPage('/exams/:id/submissions', 'admin-exam-submissions', () => import('../views/admin/AdminExamSubmissionsView.vue')),
  adminPage('/exams/:id/monitor', 'admin-exam-monitor', () => import('../views/admin/AdminExamMonitorView.vue')),
  adminPage('/exams/:id/stats', 'admin-exam-stats', () => import('../views/admin/AdminExamStatsView.vue')),
  adminPage('/exams/:id/export', 'admin-exam-export', () => import('../views/admin/AdminExamExportView.vue')),
  adminPage('/exams/:id/report/:sid', 'admin-exam-report', () => import('../views/admin/AdminExamReportView.vue')),
  { path: '/:pathMatch(.*)*', name: 'admin-not-found', component: () => import('../views/error/NotFoundView.vue') },
]
