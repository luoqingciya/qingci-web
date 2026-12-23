<script setup lang="ts">
import '../styles/admin.css'
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  LayoutDashboard, Compass, FileText, Tags, MessagesSquare, GraduationCap, ListChecks, NotebookPen,
  Wrench, Globe, ShieldCheck, Server, Activity, Terminal, DatabaseBackup, Settings, LockKeyhole,
  Orbit, ChevronDown, PanelLeftClose, PanelLeftOpen, Menu, X, Star, History, Plus, ArrowUpRight, LogOut,
} from '@lucide/vue'
import AdminSearch from './AdminSearch.vue'
import AdminNotifications from './AdminNotifications.vue'
import { areaPath, homeUrl } from '../utils/nav'
import { useAuthStore } from '../stores/auth'
import { useAdminPreference } from '../composables/useAdminPreference'
import { useDialog } from '../composables/useDialog'
import { useToast } from '../composables/useToast'

const groups = [
  { title: '概览', links: [{ path: '/dashboard', label: '仪表盘', icon: LayoutDashboard }] },
  { title: '门户与内容', links: [
    { path: '/portal', label: '导航门户', icon: Compass },
    { path: '/posts', label: '文章', icon: FileText },
    { path: '/taxonomy', label: '标签分类', icon: Tags },
    { path: '/shares', label: '动态', icon: MessagesSquare },
    { path: '/exams', label: '考试', icon: GraduationCap },
  ] },
  { title: '个人工具', links: [
    { path: '/todos', label: '待办', icon: ListChecks },
    { path: '/notes', label: '笔记', icon: NotebookPen },
    { path: '/tools', label: '工具箱', icon: Wrench },
  ] },
  { title: '服务托管', links: [
    { path: '/sites', label: '静态站点', icon: Globe },
    { path: '/certs', label: '证书与反代', icon: ShieldCheck },
  ] },
  { title: '基础设施', links: [
    { path: '/server', label: '服务器', icon: Server },
    { path: '/ops', label: '运维', icon: Activity },
    { path: '/shell', label: '终端', icon: Terminal },
    { path: '/backup', label: '备份', icon: DatabaseBackup },
    { path: '/settings', label: '站点设置', icon: Settings },
    { path: '/security', label: '安全', icon: LockKeyhole },
  ] },
]
const route = useRoute()
const router = useRouter()
const auth = useAuthStore()
const toast = useToast()
const dialog = useDialog()
const panel = ref<HTMLElement>()
const drawer = ref<HTMLDialogElement>()
const small = matchMedia('(max-width: 60rem)')
const mobile = ref(small.matches)
const slim = useAdminPreference('slim', false)
const closed = useAdminPreference<string[]>('groups', [])
const stars = useAdminPreference<string[]>('stars', [])
const recent = useAdminPreference<string[]>('recent', [])
const compact = computed(() => slim.value && !mobile.value)
const all = groups.flatMap(g => g.links)
const parent = computed(() => all.find(link => {
  const path = areaPath('admin', link.path)
  return route.path === path || route.path.startsWith(path + '/')
}))
const section = computed(() => groups.find(g => g.links.some(l => l.path === parent.value?.path)))
const subpage = computed(() => route.path !== areaPath('admin', parent.value?.path ?? '/'))
const menu = computed(() => {
  const favorites = all.filter(item => stars.value.includes(item.path))
  return favorites.length && !compact.value ? [{ title: '收藏', links: favorites }, ...groups] : groups
})
const history = computed(() => recent.value.flatMap(path => all.filter(l => l.path === path && l !== parent.value)))
function toggle(list: string[], key: string) {
  const index = list.indexOf(key)
  if (index === -1) list.push(key)
  else list.splice(index, 1)
}
function resize() {
  if (mobile.value) drawer.value?.close()
  mobile.value = small.matches
}
function reveal() {
  panel.value?.querySelector('.active')?.scrollIntoView({ block: 'nearest' })
}
function openMenu() {
  drawer.value?.showModal()
  reveal()
}
function quickNote() {
  window.dispatchEvent(new CustomEvent('qingci:quick-note'))
}
async function logout() {
  if (mobile.value) drawer.value?.close()
  if (!await dialog.confirm({ title: '退出当前账号？', message: '请先保存正在编辑的内容。', confirmText: '退出' })) return
  try {
    await auth.logout()
    await router.replace(areaPath('admin', '/login'))
  } catch { toast.error('退出失败，请重试') }
}
if (parent.value) {
  const path = parent.value.path
  recent.value = [path, ...recent.value.filter(p => p !== path)].slice(0, 5)
}
onMounted(() => {
  small.addEventListener('change', resize)
  if (!mobile.value) reveal()
})
onUnmounted(() => small.removeEventListener('change', resize))
</script>

<template>
  <div class="admin-chrome" :class="{ slim: compact }">
    <div class="admin-top">
      <button v-if="mobile" type="button" aria-label="展开导航" @click="openMenu"><Menu /></button>
      <div class="crumb">
        <span v-if="!mobile">{{ section?.title }}　/　</span>
        <RouterLink v-if="parent" :to="areaPath('admin', parent.path)">{{ parent.label }}</RouterLink>
        <span v-if="subpage">　/　{{ route.path.endsWith('/new') ? '新建' : route.name === 'admin-post-edit' || route.name === 'admin-share-edit' ? '编辑' : '详情' }}</span>
      </div>
      <AdminSearch :groups="groups" />
      <AdminNotifications />
      <button class="quick-note" type="button" aria-label="快速新建笔记" title="随手记 (Ctrl/⌘ + K)" @click="quickNote"><Plus /></button>
    </div>
    <component :is="mobile ? 'dialog' : 'aside'" ref="drawer" class="admin-nav" aria-label="管理菜单"
      @click.self="mobile && drawer?.close()">
      <div class="rail">
        <header>
          <strong v-if="!compact"><Orbit aria-hidden="true" />管理后台</strong>
          <button v-if="mobile" type="button" aria-label="收起导航" @click="drawer?.close()"><X /></button>
          <button v-else type="button" :aria-label="compact ? '展开侧栏' : '折叠侧栏'" @click="slim = !slim">
            <PanelLeftOpen v-if="compact" /><PanelLeftClose v-else />
          </button>
        </header>
        <nav ref="panel" aria-label="后台导航">
          <section v-for="group in menu" :key="group.title">
            <button v-if="!compact" class="group" type="button" :aria-expanded="!closed.includes(group.title)"
              @click="toggle(closed, group.title)">{{ group.title }}<ChevronDown /></button>
            <template v-if="compact || !closed.includes(group.title)">
              <div v-for="link in group.links" :key="link.path" class="entry" :class="{ active: link === parent }">
                <RouterLink :to="areaPath('admin', link.path)" :title="link.label" :aria-label="link.label"
                  @click="mobile && drawer?.close()">
                  <component :is="link.icon" /><span v-if="!compact">{{ link.label }}</span>
                </RouterLink>
                <button v-if="!compact" class="star" type="button" :aria-label="(stars.includes(link.path) ? '取消收藏' : '收藏') + link.label"
                  :aria-pressed="stars.includes(link.path)" @click="toggle(stars, link.path)"><Star /></button>
              </div>
            </template>
          </section>
          <details v-if="!compact && history.length">
            <summary><History /> 最近访问</summary>
            <RouterLink v-for="link in history" :key="link.path" :to="areaPath('admin', link.path)"
              @click="mobile && drawer?.close()">{{ link.label }}</RouterLink>
          </details>
        </nav>
        <footer>
          <a :href="homeUrl()" title="返回前台"><ArrowUpRight /><span v-if="!compact">返回前台</span></a>
          <div class="account">
            <RouterLink :to="areaPath('admin','/security')" title="账号安全">
              <LockKeyhole /><span v-if="!compact">{{ auth.user?.display_name || auth.user?.username }}</span>
            </RouterLink>
            <button type="button" title="退出账号" aria-label="退出账号" @click="logout"><LogOut /></button>
          </div>
        </footer>
      </div>
    </component>
  </div>
</template>

<style scoped>
.admin-chrome { display: contents; font-size: var(--text-sm); color: var(--color-text-muted); }
.admin-chrome :deep(svg) { flex: none; width: 1.05rem; height: 1.05rem; stroke-width: 1.7; }
button, a, summary, strong, header, .entry, .account, .admin-top { display: flex; align-items: center; gap: .55rem; }
button, a, summary {
  min-height: 2.1rem; padding: .3rem .55rem; background: transparent; border: none; border-radius: var(--radius-sm);
  color: inherit; cursor: pointer; font: inherit; text-align: left;
}
button:hover, a:hover, summary:hover { color: var(--color-text); background: var(--color-hover); }
.admin-top {
  position: sticky; top: 0; z-index: var(--z-nav); padding: .45rem 0; margin: 0 0 1.35rem;
  border-bottom: 1px solid var(--color-border-soft); background: var(--color-canvas-admin);
}
.crumb { display: flex; align-items: center; margin-right: auto; font-size: var(--text-xs); }
.crumb a { padding-inline: 0; color: var(--color-text); }
.admin-nav {
  position: fixed; inset: 0 auto 0 0; width: var(--admin-nav-w); height: 100dvh; max-height: none;
  padding: 0; margin: 0; background: var(--color-glass-nav-strong); z-index: var(--z-nav);
  border: none; border-right: 1px solid var(--color-border-soft); color: inherit;
}
dialog.admin-nav { width: min(19rem, 87vw); }
dialog::backdrop { background: #030409aa; }
.rail { height: 100%; display: flex; flex-direction: column; }
header, footer { padding: .55rem .65rem; flex: none; }
header { justify-content: space-between; border-bottom: 1px solid var(--color-border-soft); }
strong { padding-left: .55rem; color: var(--color-text); font-size: 1rem; }
header strong svg { width:1.55rem; height:1.55rem; color:var(--color-accent); }
header strong { letter-spacing:.04em; }
.rail { background:linear-gradient(155deg, #171923, #0e1018 38%, #10121b); }
.admin-top { background:color-mix(in srgb, var(--color-canvas-admin) 90%,transparent); backdrop-filter:blur(18px); }
.admin-top .quick-note {
  color:var(--color-accent); background:var(--color-accent-soft); justify-content:center;
  min-width:2.1rem; border:1px solid transparent;
}
.admin-top .quick-note:hover { border-color:var(--color-accent-border); }
@media(min-width:60.01rem) {
  header { min-height:var(--admin-bar-height); }
  .admin-top { padding-block:.35rem; }
}
@media(hover:hover) and (pointer:fine) {
  .entry:not(:hover,:focus-within) .star[aria-pressed=false] { opacity:0; }
  .entry:is(:hover,:focus-within) .star[aria-pressed=false] { opacity:1; }
  .star[aria-pressed=false]:hover { color:var(--color-accent); }
  .entry:hover { background-color:var(--color-hover); }
  .entry :is(a, button):hover { background:transparent; }
}
@media(prefers-reduced-motion:no-preference) {
  .entry, .star, .group, .admin-top button { transition:background-color .18s, opacity .16s, color .18s, border-color .18s; }
  .group svg, .entry a svg, .quick-note svg { transition:transform .22s var(--ease-out); }
  .entry a:hover svg { transform:translateX(2px); }
  .quick-note:hover svg { transform:rotate(90deg); }
  .star[aria-pressed=true]:focus svg { animation:favorite .32s var(--ease-out); }
  .active a svg { animation:active-link .3s var(--ease-out); }
}
@keyframes favorite { 0% { transform:scale(.72); } 55% { transform:scale(1.24) rotate(12deg); } }
@keyframes active-link { from { transform:translateX(-4px); opacity:.5; } }
nav { flex: 1; overflow-y: auto; padding: .4rem .55rem; overscroll-behavior: contain; scrollbar-width: thin; }
section + section { margin-top: .25rem; }
.group, summary { width: 100%; justify-content: space-between; color: var(--color-text-dim); font-size: .73rem; }
.group svg, .star svg { width: .83rem; height: .83rem; }
.group[aria-expanded=false] svg { transform: rotate(-90deg); }
.entry { border-radius: var(--radius-sm); }
.entry a, .account a { flex: 1; min-width: 0; }
.account span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.active { background:linear-gradient(95deg, var(--color-accent-soft), var(--color-hover)); color:var(--color-accent); box-shadow:inset 3px 0 var(--color-accent); font-weight:600; }
.star { opacity: .66; }
.star[aria-pressed=true], .entry:hover .star, .star:focus-visible { opacity: 1; }
.star[aria-pressed=true] svg { fill: var(--color-accent); color: var(--color-accent); }
footer { border-top: 1px solid var(--color-border-soft); }
.slim :is(header, a, button) { justify-content: center; }
.slim .account { flex-direction: column; gap: 0; }
.slim section + section { border-top: 1px solid var(--color-border-soft); padding-top: .25rem; }
@media (min-width: 60.01rem) and (max-height: 65rem) {
  nav :is(button,a,summary) { min-height:1.8rem; padding-block:.16rem; }
  nav .group { min-height:1.65rem; }
  nav { padding-block:.18rem; }
  section + section { margin-top:.32rem; }
}
@media (max-width: 60rem) {
  .admin-top { padding: .4rem .75rem; margin: -1rem -1rem 1rem; gap: .25rem; background: var(--color-glass-nav-strong); }
  button, a, summary { min-height: 2.6rem; }
  .admin-top :deep(.trigger) { padding: .45rem; margin: 0; box-shadow: none; min-height: 2.4rem; }
  .admin-top :deep(.trigger span), .admin-top :deep(kbd) { display: none; }
  .star { padding-inline: .85rem; }
  .admin-top :deep(.trigger) { background:none; border-color:transparent; }
  .admin-top { isolation:isolate; padding-block:.35rem; }
}
</style>
