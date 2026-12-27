<script setup lang="ts">
import AdminDisclosure from '../../components/AdminDisclosure.vue'
import {
  ArrowUp, ArrowDown, ArrowUpRight, Check, Settings, Globe, RefreshCw, ListChecks, CalendarClock, AlarmClock, Notebook,
  Files, ClipboardCheck, Activity, DatabaseBackup, GitBranch, SquarePen, Send, ListPlus, NotebookPen,
  CloudUpload, Link2, Terminal, Cpu, MemoryStick, HardDrive, Database, ShieldCheck,
} from '@lucide/vue'
import AdminHorizon from '../../components/AdminHorizon.vue'
/**
 * 后台仪表盘（规划书 10.4）：登录后的落地页。
 *
 * 聚合最近文章（含草稿）、最近动态、待办统计、待评判答卷与快捷入口。
 *
 * **统计口径**：所有数字都是**本次请求实时计算**的，不是缓存快照，
 * 因此 `generated_at` 的含义就是「统计截至时间」，页面上如实这么写。
 * 待评判 > 0 时给出醒目入口并提示统计为暂定值（主观题未计分）。
 */
import { computed, onMounted, onUnmounted, ref } from 'vue'

import { fetchDashboard, setTodoStatus } from '../../api/workspace'
import AdminInsights from '../../components/AdminInsights.vue'
import { useAdminHealth } from '../../stores/adminHealth'
import { useAdminPreference } from '../../composables/useAdminPreference'
import type { Dashboard, PostBrief } from '../../api/types'
import ContentPage from '../../components/ContentPage.vue'
import PageState from '../../components/PageState.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { useToast } from '../../composables/useToast'
import { formatDate, formatDateTime } from '../../utils/format'
import { serverAlerts } from '../../utils/serverAlerts'
import { areaPath } from '../../utils/nav'

const management = [
  { path: '/portal', label: '管理服务导航', icon: Link2 },
  { path: '/sites', label: '静态站点', icon: Globe },
  { path: '/shell', label: '远程终端', icon: Terminal },
  { path: '/backup', label: '备份与恢复', icon: DatabaseBackup },
]
const toast = useToast()
const data = ref<Dashboard | null>(null)
const health = useAdminHealth()
const serverStatus = computed(() => health.server)
const overviewFailed = computed(() => !health.loading && !health.server)
const insightsVersion = ref(0)
const shortcuts = [
  { name:'写文章', icon:SquarePen, path:'/posts/new' },
  { name:'发动态', icon:Send, path:'/shares/new' },
  { name:'新建待办', icon:ListPlus, path:'/todos' },
  { name:'随手记', icon:NotebookPen, path:'' },
  { name:'上传文件', icon:CloudUpload, path:'/tools?tab=drops' },
  { name:'创建短链', icon:Link2, path:'/tools?tab=links' },
  { name:'终端', icon:Terminal, path:'/shell' },
  { name:'静态站点', icon:Globe, path:'/sites' },
  { name:'备份与恢复', icon:DatabaseBackup, path:'/backup' },
  { name:'Git 备份', icon:GitBranch, path:'/git-backup' },
  { name:'站点设置', icon:Settings, path:'/settings' },
]
const defaults = shortcuts.slice(0,4).map(s => s.name)
const selected = useAdminPreference<string[]>('shortcuts', defaults.slice())
const pinned = computed(() => shortcuts.filter(s => selected.value.includes(s.name)))
const panels = ['工作概览', '内容与待办', '服务器与证书', '流量与活动']
const order = useAdminPreference('dashboard-order', panels.slice())
const hidden = useAdminPreference<string[]>('dashboard-hidden', [])
const layout = computed(() => [...new Set([...order.value, ...panels])].filter(k => panels.includes(k)))
function move(index: number, offset: number) {
  const list = layout.value.slice()
  list.splice(index + offset, 0, ...list.splice(index, 1))
  order.value = list
}
const down = computed(() => health.services?.filter(s => s.health_status === 'down').length)
const latest = computed(() => health.backups?.[0])
const alerts = computed(() => serverStatus.value ? serverAlerts(serverStatus.value) : [])
const loading = ref(true)
const refreshing = ref(false)
const error = ref<string | null>(null)

let revision = 0
let pending: AbortController | undefined
let lastInsightsRefresh = 0
const stale = ref(false)
const completing = ref(new Set<number>())

async function completeTask(id: number) {
  if (completing.value.has(id)) return
  completing.value.add(id)
  try {
    await setTodoStatus(id, 1)
    toast.success('待办已完成')
    await load({ silent: true })
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '更新失败')
  } finally {
    completing.value.delete(id)
  }
}

function refreshVisible() {
  if (document.visibilityState === 'visible' && !refreshing.value && !loading.value) {
    void load({ silent: true, refreshInsights: Date.now() - lastInsightsRefresh >= 60000 })
  }
}

const todoStats = computed(() => data.value?.todos ?? { pending: 0, due_today: 0, overdue: 0 })

const stats = computed(() => {
  const { pending, due_today, overdue } = todoStats.value
  const backup = latest.value
  return [
    { label: '待办中', value: pending, path: '/todos?status=0', icon: ListChecks },
    { label: '今日到期', value: due_today, path: '/todos?due=today', icon: CalendarClock, warn: due_today },
    { label: '已逾期', value: overdue, path: '/todos?due=overdue', icon: AlarmClock, danger: overdue },
    { label: '笔记', value: data.value?.notes_count, path: '/notes', icon: Notebook },
    { label: '草稿', value: data.value?.drafts_count, path: '/posts?status=0', icon: Files },
    { label: '待评判', value: data.value?.pending_reviews, path: '/exams', icon: ClipboardCheck, warn: data.value?.pending_reviews },
    { label: '异常服务', value: down.value, path: '/portal', icon: Activity, danger: down.value },
    {
      label: '最近备份', date: backup && formatDate(backup.created_at), path: '/backup', icon: DatabaseBackup,
      value: backup ? (backup.status === 'success' ? '成功' : '失败') : health.backups ? '暂无' : undefined,
      danger: backup?.status === 'failed',
    },
  ]
})

function isScheduledPost(post: PostBrief): boolean {
  return post.status === 1 && Boolean(post.published_at) && new Date(post.published_at!).getTime() > Date.now()
}

function formatBytesShort(bytes: number): string {
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(1)} GB`
}

function formatUptimeShort(secs: number): string {
  const days = Math.floor(secs / 86400)
  const hours = Math.floor((secs % 86400) / 3600)
  const mins = Math.floor((secs % 3600) / 60)
  if (days > 0) return `${days}天 ${hours}小时`
  if (hours > 0) return `${hours}小时 ${mins}分`
  return `${mins}分钟`
}

const rootDisk = computed(() => {
  const list = serverStatus.value?.disks ?? []
  return list.find((d) => d.mount_point === '/') ?? list[0] ?? null
})

async function load(options: { silent?: boolean; refreshInsights?: boolean } = {}): Promise<void> {
  pending?.abort()
  pending = new AbortController()
  const request = ++revision
  const silent = options.silent ?? false
  if (silent && data.value) {
    refreshing.value = true
  } else {
    loading.value = true
  }
  error.value = null
  try {
    const result = await fetchDashboard(pending.signal)
    if (request !== revision) return
    data.value = result
    stale.value = false
    // 勾选待办、保存笔记只更新工作台，不重复请求服务器、流量和登录记录。
    if (!lastInsightsRefresh || options.refreshInsights) {
      lastInsightsRefresh = Date.now()
      insightsVersion.value++
      void health.refresh(Boolean(options.refreshInsights))
    }
  } catch (err) {
    if (request !== revision) return
    stale.value = true
    const msg = err instanceof Error ? err.message : '加载失败'
    if (data.value) toast.error(msg)
    else error.value = msg
  } finally {
    if (request === revision) {
      loading.value = false
      refreshing.value = false
    }
  }
}

function openQuickNote() {
  window.dispatchEvent(new CustomEvent('qingci:quick-note'))
}

function onQuickNoteSaved(): void {
  void load({ silent: true })
}

onMounted(() => {
  setPageMeta({ title: '仪表盘' })
  document.addEventListener('visibilitychange', refreshVisible)
  window.addEventListener('online', refreshVisible)
  window.addEventListener('qingci:note-saved', onQuickNoteSaved)
  void load()
})

onUnmounted(() => {
  revision++
  pending?.abort()
  document.removeEventListener('visibilitychange', refreshVisible)
  window.removeEventListener('online', refreshVisible)
  window.removeEventListener('qingci:note-saved', onQuickNoteSaved)
})
</script>

<template>
  <ContentPage area="admin">

    <header class="dashboard-head">
      <div class="sky"><AdminHorizon /></div>
      <h1 class="title">仪表盘</h1>
      <!-- 统计口径是「本次打开时实时计算」，把时间放在标题右侧而不是页尾：
           它修饰的是整页数字，放在最底部会被当成页脚信息忽略。 -->
      <div v-if="data" class="head__meta">
        <span><span class="as-of">统计截至 </span>{{ formatDateTime(data.generated_at) }}</span>
        <button class="link refresh" aria-label="刷新" type="button" :aria-busy="refreshing" :disabled="refreshing" @click="load({ silent: true, refreshInsights: true })">
          <RefreshCw :size="15" aria-hidden="true" /> 刷新
        </button>
        <AdminDisclosure class="layout" label="自定义布局">
            <div class="layout-row" v-for="(key,i) in layout" :key="key">
              <label><input type="checkbox" :checked="!hidden.includes(key)"
                @change="hidden = hidden.includes(key) ? hidden.filter(k => k !== key) : [...hidden,key]" /> {{ key }}</label>
              <button :disabled="!i" :aria-label="'上移' + key" @click="move(i,-1)"><ArrowUp :size="16" /></button>
              <button :disabled="i === layout.length-1" :aria-label="'下移' + key" @click="move(i,1)"><ArrowDown :size="16" /></button>
            </div>
            <fieldset class="shortcuts">
              <legend>常用操作 · 本机保存</legend>
              <label v-for="s in shortcuts" :key="s.name">
                <input type="checkbox" v-model="selected" :value="s.name" /> {{ s.name }}
              </label>
            </fieldset>
            <button class="link" @click="hidden = []; order = panels.slice(); selected = defaults.slice(); toast.success('已恢复默认布局')">重置布局</button>
        </AdminDisclosure>
      </div>
    </header>

    <PageState v-if="loading" kind="loading" title="正在加载仪表盘" />
    <PageState v-else-if="error" kind="error" title="仪表盘加载失败" :description="error" action-label="重试" @action="load" />

    <template v-else-if="data">
      <p v-if="stale" role="alert" class="muted">刷新未成功，当前数字可能已过期。请重新刷新。</p>
      <div v-if="pinned.length" class="actions" aria-label="常用操作">
        <template v-for="(item,i) in pinned" :key="item.name">
          <RouterLink v-if="item.path" class="button" :class="{ 'button--primary': !i }" :to="areaPath('admin', item.path)">
            <component :is="item.icon" :size="17" aria-hidden="true" />{{ item.name }}
          </RouterLink>
          <button v-else class="button" type="button" @click="openQuickNote"><NotebookPen :size="17" aria-hidden="true" />随手记</button>
        </template>
      </div>
      <div v-if="alerts.length || overviewFailed" class="alerts" role="status">
        <strong>需要关注</strong>
        <RouterLink v-if="overviewFailed" class="is-warn" :to="areaPath('admin', '/server')">
          未能获取服务器状态，查看详情 →
        </RouterLink>
        <RouterLink v-for="(alert, i) in alerts" :key="i" :class="'is-' + alert.level"
          :to="areaPath('admin', alert.path)">{{ alert.message }} →</RouterLink>
      </div>
      <template v-for="panel in layout.filter(k => !hidden.includes(k))" :key="panel">
      <section v-if="panel === '工作概览'" class="stats card" aria-label="工作概览">
        <RouterLink v-for="item in stats" :key="item.path" class="stat"
          :class="{ 'stat--warn': item.warn, 'stat--danger': item.danger }" :to="areaPath('admin', item.path)">
          <span class="stat__icon"><component :is="item.icon" :size="20" aria-hidden="true" /></span>
          <span class="stat__label">{{ item.label }} <small v-if="item.date">{{ item.date }}</small></span>
          <span class="stat__value">{{ item.value ?? '—' }}</span>
          <ArrowUpRight class="stat__arrow" :size="16" aria-hidden="true" />
        </RouterLink>
      </section>

      <!-- 服务器与证书实时概览 -->
      <details v-else-if="panel === '服务器与证书' && serverStatus" class="card server-strip" :open="alerts.length > 0">
        <summary>
          服务器与证书
          <span class="muted">CPU {{ serverStatus.cpu.usage_percent.toFixed(0) }}% · 内存 {{ serverStatus.memory.usage_percent.toFixed(0) }}%</span>
          <span v-if="alerts.length" class="is-warn">{{ alerts.length }} 项需关注</span>
        </summary>
        <div class="server-strip__head">
          <div class="server-strip__title">
            <span class="server-dot" :class="{ 'server-dot--warn': serverStatus.database.status !== 'up' }" aria-hidden="true" />
            <strong>{{ serverStatus.host.hostname || '本机服务器' }}</strong>
            <span class="muted">运行 {{ formatUptimeShort(serverStatus.host.uptime_seconds) }}</span>
          </div>
          <div class="server-strip__links">
            <RouterLink class="block__more" :to="areaPath('admin', '/certs')">证书管理 →</RouterLink>
            <RouterLink class="block__more" :to="areaPath('admin', '/server')">服务器详情 →</RouterLink>
          </div>
        </div>
        <div class="server-strip__grid">
          <div class="mini-metric">
            <span class="mini-metric__label"><Cpu :size="15" aria-hidden="true" />CPU</span>
            <strong class="mini-metric__val" :class="{ 'is-warn': serverStatus.cpu.usage_percent >= 75, 'is-danger': serverStatus.cpu.usage_percent >= 90 }">
              {{ serverStatus.cpu.usage_percent.toFixed(1) }}%
            </strong>
            <span class="meter" aria-hidden="true"><i :style="{ transform: 'scaleX(' + serverStatus.cpu.usage_percent / 100 + ')' }" /></span>
            <span class="mini-metric__sub">{{ serverStatus.cpu.logical_cores }} 核 · 负载 {{ serverStatus.load_avg.one.toFixed(2) }}</span>
          </div>
          <div class="mini-metric">
            <span class="mini-metric__label"><MemoryStick :size="15" aria-hidden="true" />内存</span>
            <strong class="mini-metric__val" :class="{ 'is-warn': serverStatus.memory.usage_percent >= 75, 'is-danger': serverStatus.memory.usage_percent >= 90 }">
              {{ serverStatus.memory.usage_percent.toFixed(1) }}%
            </strong>
            <span class="meter" aria-hidden="true"><i :style="{ transform: 'scaleX(' + serverStatus.memory.usage_percent / 100 + ')' }" /></span>
            <span class="mini-metric__sub">{{ formatBytesShort(serverStatus.memory.used_bytes) }} / {{ formatBytesShort(serverStatus.memory.total_bytes) }}</span>
          </div>
          <div v-if="rootDisk" class="mini-metric">
            <span class="mini-metric__label"><HardDrive :size="15" aria-hidden="true" />磁盘 ({{ rootDisk.mount_point }})</span>
            <strong class="mini-metric__val" :class="{ 'is-warn': rootDisk.usage_percent >= 80, 'is-danger': rootDisk.usage_percent >= 92 }">
              {{ rootDisk.usage_percent.toFixed(1) }}%
            </strong>
            <span class="meter" aria-hidden="true"><i :style="{ transform: 'scaleX(' + rootDisk.usage_percent / 100 + ')' }" /></span>
            <span class="mini-metric__sub">{{ formatBytesShort(rootDisk.used_bytes) }} / {{ formatBytesShort(rootDisk.total_bytes) }}</span>
          </div>
          <div class="mini-metric">
            <span class="mini-metric__label"><Database :size="15" aria-hidden="true" />数据库</span>
            <strong class="mini-metric__val" :class="serverStatus.database.status === 'up' ? 'is-ok' : 'is-danger'">
              {{ serverStatus.database.status === 'up' ? '正常' : '异常' }}
            </strong>
            <span class="mini-metric__sub">
              {{ serverStatus.database.latency_ms != null ? `${serverStatus.database.latency_ms.toFixed(1)} ms` : '—' }}
              · 网关 {{ serverStatus.gateway.status === 'up' ? '在线' : '离线' }}
            </span>
          </div>
          <div class="mini-metric">
            <span class="mini-metric__label"><ShieldCheck :size="15" aria-hidden="true" />SSL 证书</span>
            <strong
              class="mini-metric__val"
              :class="{
                'is-ok': serverStatus.ssl.total > 0 && serverStatus.ssl.expired === 0 && serverStatus.ssl.failed === 0 && serverStatus.ssl.expiring_soon === 0,
                'is-warn': serverStatus.ssl.expiring_soon > 0,
                'is-danger': serverStatus.ssl.expired > 0 || serverStatus.ssl.failed > 0,
              }"
            >
              {{ serverStatus.ssl.total ? serverStatus.ssl.active + '/' + serverStatus.ssl.total + ' 有效' : '—' }}
            </strong>
            <span class="mini-metric__sub">
              <template v-if="serverStatus.ssl.expired > 0">{{ serverStatus.ssl.expired }} 已过期</template>
              <template v-else-if="serverStatus.ssl.expiring_soon > 0">{{ serverStatus.ssl.expiring_soon }} 即将到期</template>
              <template v-else-if="serverStatus.ssl.failed > 0">{{ serverStatus.ssl.failed }} 签发失败</template>
              <template v-else>{{ serverStatus.ssl.total ? '状态正常' : '暂无证书' }}</template>
            </span>
          </div>
        </div>
        <div class="health-links">
          <RouterLink :to="areaPath('admin','/portal')">服务在线 {{ health.services?.filter(s=>s.health_status === 'up').length ?? '—' }} / {{ health.services?.length ?? '—' }}</RouterLink>
          <RouterLink :to="areaPath('admin','/certs?tab=proxy')">代理在线 {{ health.proxies?.filter(s=>s.health_status === 'up').length ?? '—' }} / {{ health.proxies?.length ?? '—' }}</RouterLink>
          <span class="muted">统计已启用项，未检测项不计入在线</span>
        </div>
      </details>
      <AdminInsights v-else-if="panel === '流量与活动'" :data="data" :version="insightsVersion" />

      <!-- 两栏：左侧是「读」，右侧是「做」。
           改版前全部单列堆叠，1440px 屏上右侧空掉一半，且待评判入口
           被挤到页面最底部——它恰恰是最需要被立刻看到的。 -->
      <div v-else-if="panel === '内容与待办'" class="grid">
        <div class="grid__main">
          <section v-if="data.due_tasks?.length" class="block">
            <h2 class="block__title">
              <span class="block__label"><CalendarClock :size="18" aria-hidden="true" />今日到期与逾期</span>
              <RouterLink class="block__more" :to="{ path: areaPath('admin', '/todos'), query: { status: 0 } }">全部待办 →</RouterLink>
            </h2>
            <ul class="list">
              <li v-for="task in data.due_tasks" :key="task.id" class="row task">
                <span class="row__title" :title="task.title">{{ task.title }}</span>
                <span class="row__meta" :class="{ late: task.overdue }">{{ task.overdue ? '逾期 · ' : '' }}{{ formatDateTime(task.due_at) }}</span>
                <button class="finish" type="button" :aria-label="'完成待办 ' + task.title"
                  :disabled="stale || completing.has(task.id)" @click="completeTask(task.id)"><Check :size="15" aria-hidden="true" />完成</button>
              </li>
            </ul>
          </section>
          <!-- 最近文章 -->
          <section class="block">
            <h2 class="block__title">
              <span class="block__label"><Files :size="18" aria-hidden="true" />最近文章</span>
              <RouterLink class="block__more" :to="areaPath('admin', '/posts')">全部 →</RouterLink>
            </h2>
            <p v-if="!data.recent_posts.length" class="muted">还没有文章。</p>
            <ul v-else class="list">
              <li v-for="post in data.recent_posts" :key="post.id" class="row">
                <RouterLink class="row__title" :to="areaPath('admin', `/posts/${post.id}`)">
                  {{ post.title }}
                </RouterLink>
                <span class="badge" :class="{ 'badge--on': post.status === 1 && !isScheduledPost(post) }">
                  {{ post.status !== 1 ? '草稿' : isScheduledPost(post) ? '定时发布' : '已发布' }}
                </span>
                <span class="row__meta">{{ formatDateTime(post.updated_at) }}</span>
              </li>
            </ul>
          </section>

          <!-- 最近动态 -->
          <section class="block">
            <h2 class="block__title">
              <span class="block__label"><Send :size="18" aria-hidden="true" />最近动态</span>
              <RouterLink class="block__more" :to="areaPath('admin', '/shares')">全部 →</RouterLink>
            </h2>
            <p v-if="!data.recent_shares.length" class="muted">还没有动态。</p>
            <ul v-else class="list">
              <li v-for="share in data.recent_shares" :key="share.id" class="row">
                <RouterLink class="row__title" :to="areaPath('admin', `/shares/${share.id}`)">
                  {{ share.content.split('\n')[0] || '（仅图片）' }}
                </RouterLink>
                <span class="row__meta">{{ formatDate(share.created_at) }}</span>
              </li>
            </ul>
          </section>
        </div>

        <div class="grid__side">
          <section v-if="data.review_groups?.length" class="block">
            <h2 class="block__title">待评判 · {{ data.pending_reviews }} 份
              <RouterLink class="block__more" :to="areaPath('admin', '/exams')">全部考试 →</RouterLink>
            </h2>
            <ul class="quick">
              <li v-for="group in data.review_groups" :key="group.exam_id">
                <RouterLink class="quick__link" :to="{ path: areaPath('admin', '/exams/' + group.exam_id + '/submissions'), query: { filter: 'pending' } }">
                  <span class="row__title">{{ group.title }}</span><span>{{ group.count }} 份 →</span>
                </RouterLink>
              </li>
            </ul>
            <p class="muted">主观题尚未计分，统计结果为暂定值。</p>
          </section>
          <section class="block">
            <h2 class="block__title"><span class="block__label"><Link2 :size="18" aria-hidden="true" />快捷入口</span></h2>
            <ul class="quick">
              <li v-for="link in management" :key="link.path">
                <RouterLink class="quick__link" :to="areaPath('admin', link.path)">
                  <span class="block__label"><component :is="link.icon" :size="16" aria-hidden="true" />{{ link.label }}</span> <span class="quick__arrow" aria-hidden="true">→</span>
                </RouterLink>
              </li>
            </ul>
          </section>

          <!-- 待评判考试：有积压时给醒目入口，无积压时保持平静 -->
          <section v-if="!data.review_groups?.length" class="block">
            <h2 class="block__title">
              待评判考试
              <RouterLink class="block__more" :to="areaPath('admin', '/exams')">考试管理 →</RouterLink>
            </h2>
            <RouterLink
              v-if="data.pending_reviews > 0"
              class="panel review review--pending"
              :to="areaPath('admin', '/exams')"
            >
              <span class="review__dot" aria-hidden="true"></span>
              <span class="review__count">{{ data.pending_reviews }}</span>
              <span class="review__text">
                份答卷等待人工评判，主观题尚未计分，统计结果为<strong>暂定值</strong>。
              </span>
              <span class="review__go">去评判 →</span>
            </RouterLink>
            <p v-else class="muted">
              <span class="review__ok">✓</span> 没有待评判的答卷。
            </p>
          </section>
        </div>
      </div>
      </template>
    </template>
  </ContentPage>
</template>

<style scoped>
.head__meta,.layout-row,.health-links { display:flex; align-items:center; gap:.75rem; flex-wrap:wrap; }
.health-links { margin-top:1rem; font-size:var(--text-xs); }
.layout-row { gap:.2rem; }
.layout label { flex:1; }
.layout button { display:inline-grid; place-items:center; padding:.45rem; min-height:2.25rem; min-width:2.25rem;
  background:none; border:none; color:var(--color-accent); cursor:pointer; border-radius:var(--radius-sm); }
.layout button:hover:not(:disabled) { background:var(--color-hover); }
.layout button:disabled { opacity:.35; cursor:default; }
.layout button.link { width:100%; border-top:1px solid var(--color-border-soft); }
.grid { margin-bottom:var(--space-6); }
.actions, .alerts {
  display: flex;
  flex-wrap: wrap;
  gap: .65rem;
  align-items: center;
  margin-bottom: var(--space-5);
}
.alerts {
  padding: .85rem 1rem;
  font-size: var(--text-sm);
  background: var(--color-warn-bg);
  border-radius: var(--radius-md);
  overflow-wrap: anywhere;
}
.alerts a:hover { text-decoration: underline; }
@media (max-width: 34rem) {
  .as-of { display:none; }
  .layout-row button { min-width:2.6rem; min-height:2.6rem; }
  .layout :deep(summary) { font-size:.78rem; }
  .stats .stat__value { font-size:1.4rem; overflow-wrap:anywhere; }
  .alerts { flex-direction: column; align-items: start; }
}
.row__meta.late { color: var(--color-danger); }

.server-strip {
  padding: var(--space-4) var(--space-5);
  margin-bottom: var(--space-6);
}
.server-strip summary { cursor:pointer; padding:.35rem 0; font-weight:500; }
.server-strip summary span { font-size:var(--text-sm); margin-inline-start:1rem; font-weight:400; }
.server-strip__head {
  margin-top:1.25rem;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  margin-bottom: 0.9rem;
}
.server-strip__title {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.55rem;
  font-size: var(--text-sm);
}
.server-strip__links {
  display: flex;
  align-items: center;
  gap: 1rem;
}
.server-dot {
  width: 0.55rem;
  height: 0.55rem;
  border-radius: 50%;
  background: var(--color-ok);
  box-shadow: 0 0 8px var(--color-ok-soft);
}
.server-dot--warn {
  background: var(--color-danger);
  box-shadow: 0 0 8px var(--color-danger-soft);
}
.server-strip__grid {
  display: grid;
  grid-template-columns: repeat(5, minmax(0, 1fr));
  border-block:1px solid var(--color-border-soft);
  padding-block:.6rem;
  gap: 0.85rem;
}
.mini-metric {
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
  min-width:0;
  padding:.45rem 0;
  overflow-wrap:anywhere;
}
.mini-metric__label {
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}
.mini-metric__val {
  font-size: 1.21rem;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}
.mini-metric__sub {
  font-size: var(--text-xs);
  color: var(--color-text-muted);
  font-variant-numeric: tabular-nums;
}
.is-ok { color: var(--color-ok); }
.is-warn { color: var(--color-warn); }
.is-danger { color: var(--color-danger); }
@media (max-width: 64rem) {
  .server-strip__grid {
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 8rem), 1fr));
  }
}
/* 标题和布局菜单在插画上方，只有插画裁切。 */
.dashboard-head {
  position:relative;
  background:linear-gradient(112deg, #1f212c, #141926 58%, #222335);
  border-radius:var(--radius-lg);
  box-shadow:inset 0 0 0 1px var(--color-border-soft);
  padding:1.4rem 1.65rem;
  min-height:8rem;
  margin-bottom:1rem;
  display:flex;
  flex-direction:column;
  align-items:flex-start;
  justify-content:center;
  gap:.5rem;
}
.sky { position:absolute; inset:0; overflow:hidden; border-radius:inherit; pointer-events:none; }
.sky svg { position:absolute; bottom:0; right:0; height:100%; }
@media(min-width:48.01rem) and (max-width:74rem) { .sky svg { height:auto; width:63%; } }
.dashboard-head .title { position:relative; margin:0; font-size:var(--text-2xl); }
.head__meta {
  position:relative; color:var(--color-text-muted); font-size:var(--text-xs);
  font-variant-numeric:tabular-nums;
}
.refresh { display:flex; align-items:center; gap:.35rem; }
.layout :deep(summary) { background:#161922a6; }
.actions .button { flex:1 1 auto; padding-inline:.55rem; }
.actions :is(a,button):not(.button--primary) svg { color:var(--color-accent); }
.stats {
  display:grid;
  grid-template-columns:repeat(4,minmax(0,1fr));
  margin-bottom:var(--space-5);
  padding:.3rem;
}
.stat {
  --tint:var(--color-accent);
  position:relative;
  min-width:0; display:grid; grid-template-columns:auto minmax(0,1fr);
  align-items:center; gap:.2rem .9rem;
  padding:1rem 1.25rem;
  border-radius:var(--radius-sm);
  transition:background-color .18s;
}
.stat:nth-child(2),.stat:nth-child(5) { --tint:#a2c7ef; }
.stat:nth-child(4),.stat:nth-child(7) { --tint:#94d4c1; }
.stat:nth-child(3),.stat:nth-child(6) { --tint:#c3b4f4; }
.stat.stat--danger { --tint:var(--color-danger); }
.stat.stat--warn { --tint:var(--color-warn); }
.stat__icon {
  grid-row:span 2; width:2.5rem; aspect-ratio:1; display:grid; place-items:center;
  background:color-mix(in srgb, var(--tint) 11%, transparent);
  color:var(--tint); border-radius:.8rem;
}
.stat__value { font-size:1.55rem; font-weight:600; line-height:1.15; font-variant-numeric:tabular-nums; }
.stat:last-child .stat__value { font-size:1.24rem; }
.stat__label { font-size:var(--text-sm); }
.stat__label small { display:block; }
.stat__arrow { position:absolute; right:.8rem; top:1rem; color:var(--tint); opacity:0; }
.stat:is(:hover,:focus-visible) { background:color-mix(in srgb,var(--tint) 7%,transparent); }
.stat:is(:hover,:focus-visible) .stat__arrow { opacity:1; }
.stat:nth-child(n+5)::before {
  content:""; height:1px; position:absolute; inset:0 0 auto; background:var(--color-border-soft);
}
.mini-metric__label { display:flex; align-items:center; gap:.4rem; }

.meter { height:4px; width:88%; margin:.2rem 0; background:var(--color-border-soft); border-radius:4px; overflow:hidden; }
.meter i { display:block; height:100%; background:var(--tone,var(--color-accent)); transform-origin:left; border-radius:inherit; }
.mini-metric:nth-child(2) { --tone:#94d4c1; }
.mini-metric:nth-child(3) { --tone:#a2c7ef; }
.is-warn + .meter { --tone:var(--color-warn); }
.is-danger + .meter { --tone:var(--color-danger); }

@media(max-width:74rem) {
  .sky { mask-image:linear-gradient(90deg, transparent 46%, black 74%); }
  .stat { padding:1rem .7rem; gap:.2rem .6rem; }
  .stat__arrow { display:none; }
  .actions .button { font-size:.82rem; padding-inline:.4rem; }
}
@media(max-width:48rem) {
  .actions { display:grid; grid-template-columns:repeat(auto-fit,minmax(min(100%, 8rem),1fr)); gap:.75rem; }
  .server-strip summary span { display:block; margin:.4rem 0 0 1rem; }
  .sky svg { height:auto; width:76%; }
  .head__meta { gap:.45rem; }
  .dashboard-head { padding:1rem; min-height:7rem; }
}
@media(max-width:42rem) {
  .stat:nth-child(n+3) { border-top:1px solid var(--color-border-soft); border-radius:0; }
  .stat:nth-child(n+5)::before { display:none; }
  .sky { bottom:3rem; mask-image:linear-gradient(0deg,transparent,black 30%),linear-gradient(90deg, transparent 24%,black 57%); mask-composite:intersect; }
  .sky svg { width:min(100%,26rem); }
  .dashboard-head { min-height:0; padding:.85rem .8rem .55rem; gap:1rem; }
  .dashboard-head .title { font-size:1.45rem; }
  .head__meta { width:100%; justify-content:space-between; gap:.2rem; }
  .head__meta > span { margin-right:auto; font-size:.72rem; }
  .refresh { font-size:.78rem; }
  .layout :deep(summary) { padding-inline:.4rem; gap:.25rem; }
  .stats .stat { padding:.75rem .55rem; gap:.2rem .55rem; }
  .stat__icon { width:2rem; border-radius:.6rem; }
  .stat__icon svg { width:17px; }
  .stat__label { font-size:.8rem; overflow-wrap:anywhere; }
  .actions .button { padding-inline:.1rem; gap:.28rem; border-color:var(--color-border); }

  .actions .button--primary { border-color:transparent; }
  .refresh { justify-content:center; min-width:44px; }
  .stats { grid-template-columns:repeat(2, minmax(0,1fr)); }
}
@media(max-width:24rem) {
  .refresh { font-size:0; gap:0; }
  .head__meta > span { font-size:.68rem; }
  .layout :deep(summary) { font-size:.75rem; }
  .actions .button { font-size:.76rem; }
}
@media(prefers-reduced-motion:no-preference) {
  .stat__icon, .stat__arrow { transition:transform .25s var(--ease-out), opacity .18s; }
  .stat__arrow { transform:translate(-4px,4px); }
  .stat:is(:hover,:focus-visible) .stat__arrow { transform:none; }
  .stat:is(:hover,:focus-visible) .stat__icon { transform:translateY(-2px); }
  .meter i { transition:transform .5s var(--ease-out); animation:fill-meter .78s .16s var(--ease-out) backwards; }
  .refresh[aria-busy=true] svg { animation:refresh .9s linear infinite; }
}
@keyframes fill-meter { from { transform:scaleX(0); } }
@keyframes refresh { to { transform:rotate(1turn); } }

/* 12 列黄金分栏（8 : 4）：左「读」右「做」 */
.grid {
  display: grid;
  grid-template-columns: repeat(12, minmax(0, 1fr));
  gap: var(--grid-gutter);
  align-items: start;
}

.grid__main {
  grid-column: span 8 / span 8;
  display: flex;
  flex-direction: column;
  gap: var(--grid-gutter);
  min-width: 0;
}

.grid__side {
  grid-column: span 4 / span 4;
  display: flex;
  flex-direction: column;
  gap: var(--grid-gutter);
  min-width: 0;
}

@media (max-width: 64rem) {
  .grid__main,
  .grid__side {
    grid-column: span 12 / span 12;
  }
}

.block {
  padding: var(--space-5) var(--space-6);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-md);
  background: var(--color-surface);
  box-shadow: var(--shadow-card);
}

.block__title {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  margin: 0 0 0.6rem;
  font-size: var(--text-base);
  font-weight: 600;
}

.block__more {
  display: inline-flex;
  align-items: center;
  padding: 0.18rem 0.45rem;
  margin-right: -0.45rem;
  border-radius: var(--radius-xs);
  font-size: var(--text-xs);
  font-weight: 500;
  color: var(--color-text-muted);
  transition:
    color 0.16s var(--ease-out),
    background-color 0.16s var(--ease-out);
}

.block__more:hover {
  color: var(--color-accent);
  background: var(--color-hover);
}

/* 快捷入口：索引式链接列表 */
.quick {
  margin: 0;
  padding: 0;
  list-style: none;
}

.quick li + li {
  border-top: 1px solid var(--color-border-soft);
}

.quick__link {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  padding: .9rem .6rem;
  margin-inline: -0.55rem;
  border-radius: var(--radius-sm);
  font-size: var(--text-base);
  color: var(--color-text-muted);
  transition:
    color 0.16s var(--ease-out),
    background-color 0.16s var(--ease-out);
}

.quick__link:hover {
  color: var(--color-accent);
  background: var(--color-hover);
}

.quick__arrow {
  color: var(--color-text-dim);
  transition:
    color 0.16s var(--ease-out),
    transform 0.16s var(--ease-out);
}

.quick__link:hover .quick__arrow {
  color: var(--color-accent);
  transform: translateX(2px);
}

.list {
  margin: 0;
  padding: 0;
  list-style: none;
}

.row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  padding: .8rem .5rem;
  margin-inline: -0.5rem;
  border-bottom: 1px solid var(--color-border-soft);
  border-radius: var(--radius-xs);
  font-size: var(--text-base);
  transition: background-color 0.16s var(--ease-out);
}

.row:hover {
  background: var(--color-hover);
}

.row:last-child {
  border-bottom: none;
  padding-bottom: 0;
}

.row__title {
  flex: 1;
  min-width: 10rem;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  transition: color 0.16s ease;
}

.row__title:hover {
  color: var(--color-accent);
}

.row__meta {
  font-size: var(--text-xs);
  color: var(--color-text-dim);
  white-space: nowrap;
  font-variant-numeric: tabular-nums;
}

.badge {
  padding: 0.05rem 0.45rem;
  font-size: 0.6875rem;
}

.muted {
  margin: 0;
  font-size: var(--text-sm);
  line-height: 1.7;
  color: var(--color-text-muted);
}

/* 待评判面板嵌在 .block 里，不能再套一层卡片——改成带语义色的提示块。
   右栏宽度约 270px，用 flex 横排时「数字 + 说明 + 入口」三者会互相挤压，
   说明文字被压成两三个字一行。改为块级流动：数字与说明同行换行，
   入口独占一行。 */
.review {
  display: block;
  padding: 0.8rem 0.9rem;
  border: 1px solid var(--color-warn-soft);
  border-radius: var(--radius-sm);
  background: rgba(255, 208, 138, 0.06);
  font-size: var(--text-sm);
  line-height: 1.7;
}

.review__dot {
  display: none;
}

.review__count {
  display: inline-block;
  margin-right: 0.3rem;
  font-size: 1.6rem;
  font-weight: 600;
  line-height: 1;
  vertical-align: -0.08em;
  font-variant-numeric: tabular-nums;
}

.review__text {
  display: inline;
}

.review__go {
  display: block;
  margin-top: 0.5rem;
  white-space: nowrap;
}

.review__ok {
  margin-right: 0.3rem;
}

@media (max-width: 48rem) {
  .grid {
    grid-template-columns: 1fr;
  }

  .grid__main,
  .grid__side {
    grid-column: auto;
  }

  .block {
    padding: var(--space-4);
  }
}
.shortcuts { display:grid; grid-template-columns:1fr 1fr; padding:.4rem 0; margin:.5rem 0 0; border:none; min-width:0; font-size:.82rem; }
.shortcuts legend { font-size:.78rem; color:var(--color-text-muted); padding:.25rem .45rem; }
.layout :deep(.options) { overscroll-behavior:contain; }
@media(max-width:25rem) { .layout :deep(.options) { max-width:calc(100vw - 3rem); } }
.block__label, .finish { display:inline-flex; gap:.55rem; align-items:center; }
.block__label svg { color:var(--color-accent); }
.quick__link svg { color:var(--color-text-muted); }
.block__title { align-items:center; }
.finish {
  color:var(--color-accent); font:inherit; font-size:var(--text-xs); background:var(--color-accent-soft);
  border:1px solid transparent; padding:.4rem .75rem; border-radius:var(--radius-sm); min-height:var(--tap-size); cursor:pointer;
}
.finish:enabled:hover { border-color:var(--color-accent-border); }
.finish:disabled { opacity:.65; cursor:wait; }
.task .row__title { min-width:0; }
.task .row__title:hover { color:inherit; }
@media(max-width:42rem) {
  .task { display:grid; grid-template-columns:minmax(0,1fr) auto; gap:.25rem .75rem; }
  .task .row__meta { grid-area:2 / 1; }
  .task .finish { grid-area:1 / 2 / 3 / 3; }
  .row:not(.task) .row__title { min-width:0; }
  .row:not(.task) .row__meta { flex-basis:100%; }
  .block__title { flex-wrap:wrap; }
}
</style>
