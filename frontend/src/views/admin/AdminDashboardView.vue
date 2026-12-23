<script setup lang="ts">
import PageHeader from '../../components/PageHeader.vue'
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
import { fetchServerStatus, type ServerStatus } from '../../api/system'
import type { Dashboard, PostBrief } from '../../api/types'
import AdminNav from '../../components/AdminNav.vue'
import ContentPage from '../../components/ContentPage.vue'
import PageState from '../../components/PageState.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { useToast } from '../../composables/useToast'
import { formatDate, formatDateTime } from '../../utils/format'
import { areaPath } from '../../utils/nav'

const toast = useToast()
const data = ref<Dashboard | null>(null)
const serverStatus = ref<ServerStatus | null>(null)
const loading = ref(true)
const refreshing = ref(false)
const error = ref<string | null>(null)

let revision = 0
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
    void load({ silent: true })
  }
}

const todoStats = computed(() => data.value?.todos ?? { pending: 0, due_today: 0, overdue: 0 })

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

async function loadServerOverview(): Promise<void> {
  try {
    serverStatus.value = await fetchServerStatus()
  } catch {
    // 服务器概览为辅助信息，不阻塞仪表盘主体加载
  }
}

async function load(options: { silent?: boolean } = {}): Promise<void> {
  const request = ++revision
  const silent = options.silent ?? false
  if (silent && data.value) {
    refreshing.value = true
  } else {
    loading.value = true
  }
  error.value = null
  try {
    const result = await fetchDashboard()
    if (request !== revision) return
    data.value = result
    stale.value = false
    void loadServerOverview()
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
  document.removeEventListener('visibilitychange', refreshVisible)
  window.removeEventListener('online', refreshVisible)
  window.removeEventListener('qingci:note-saved', onQuickNoteSaved)
})
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <PageHeader title="仪表盘">
      <!-- 统计口径是「本次打开时实时计算」，把时间放在标题右侧而不是页尾：
           它修饰的是整页数字，放在最底部会被当成页脚信息忽略。 -->
      <div v-if="data" class="head__meta">
        <span>统计截至 {{ formatDateTime(data.generated_at) }}</span>
        <button class="link" type="button" :disabled="refreshing" @click="load({ silent: true })">
          {{ refreshing ? '刷新中…' : '刷新' }}
        </button>
      </div>
    </PageHeader>

    <PageState v-if="loading" kind="loading" title="正在加载仪表盘" />
    <PageState v-else-if="error" kind="error" title="仪表盘加载失败" :description="error" action-label="重试" @action="load" />

    <template v-else-if="data">
      <p v-if="stale" role="alert" class="muted">刷新未成功，当前数字可能已过期。请重新刷新。</p>
      <!-- 统计 -->
      <section class="stats">
        <RouterLink class="card stat" :to="{ path: areaPath('admin', '/todos'), query: { status: 0 } }">
          <span class="stat__value">{{ todoStats.pending }}</span>
          <span class="stat__label">待办中</span>
        </RouterLink>
        <RouterLink
          class="card stat"
          :class="{ 'stat--warn': todoStats.due_today > 0 }"
          :to="{ path: areaPath('admin', '/todos'), query: { due: 'today' } }"
        >
          <span class="stat__value">{{ todoStats.due_today }}</span>
          <span class="stat__label">今日到期</span>
        </RouterLink>
        <RouterLink
          class="card stat"
          :class="{ 'stat--danger': todoStats.overdue > 0 }"
          :to="{ path: areaPath('admin', '/todos'), query: { due: 'overdue' } }"
        >
          <span class="stat__value">{{ todoStats.overdue }}</span>
          <span class="stat__label">已逾期</span>
        </RouterLink>
        <RouterLink class="card stat" :to="areaPath('admin', '/notes')">
          <span class="stat__value">{{ data.notes_count }}</span>
          <span class="stat__label">笔记</span>
        </RouterLink>
      </section>

      <!-- 服务器与证书实时概览 -->
      <section v-if="serverStatus" class="card server-strip" aria-label="服务器与证书概览">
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
            <span class="mini-metric__label">CPU</span>
            <strong class="mini-metric__val" :class="{ 'is-warn': serverStatus.cpu.usage_percent >= 75, 'is-danger': serverStatus.cpu.usage_percent >= 90 }">
              {{ serverStatus.cpu.usage_percent.toFixed(1) }}%
            </strong>
            <span class="mini-metric__sub">{{ serverStatus.cpu.logical_cores }} 核 · 负载 {{ serverStatus.load_avg.one.toFixed(2) }}</span>
          </div>
          <div class="mini-metric">
            <span class="mini-metric__label">内存</span>
            <strong class="mini-metric__val" :class="{ 'is-warn': serverStatus.memory.usage_percent >= 75, 'is-danger': serverStatus.memory.usage_percent >= 90 }">
              {{ serverStatus.memory.usage_percent.toFixed(1) }}%
            </strong>
            <span class="mini-metric__sub">{{ formatBytesShort(serverStatus.memory.used_bytes) }} / {{ formatBytesShort(serverStatus.memory.total_bytes) }}</span>
          </div>
          <div v-if="rootDisk" class="mini-metric">
            <span class="mini-metric__label">磁盘 ({{ rootDisk.mount_point }})</span>
            <strong class="mini-metric__val" :class="{ 'is-warn': rootDisk.usage_percent >= 80, 'is-danger': rootDisk.usage_percent >= 92 }">
              {{ rootDisk.usage_percent.toFixed(1) }}%
            </strong>
            <span class="mini-metric__sub">{{ formatBytesShort(rootDisk.used_bytes) }} / {{ formatBytesShort(rootDisk.total_bytes) }}</span>
          </div>
          <div class="mini-metric">
            <span class="mini-metric__label">数据库</span>
            <strong class="mini-metric__val" :class="serverStatus.database.status === 'up' ? 'is-ok' : 'is-danger'">
              {{ serverStatus.database.status === 'up' ? '正常' : '异常' }}
            </strong>
            <span class="mini-metric__sub">
              {{ serverStatus.database.latency_ms != null ? `${serverStatus.database.latency_ms.toFixed(1)} ms` : '—' }}
              · 网关 {{ serverStatus.gateway.status === 'up' ? '在线' : '离线' }}
            </span>
          </div>
          <div class="mini-metric">
            <span class="mini-metric__label">SSL 证书</span>
            <strong
              class="mini-metric__val"
              :class="{
                'is-ok': serverStatus.ssl.expired === 0 && serverStatus.ssl.failed === 0 && serverStatus.ssl.expiring_soon === 0,
                'is-warn': serverStatus.ssl.expiring_soon > 0,
                'is-danger': serverStatus.ssl.expired > 0 || serverStatus.ssl.failed > 0,
              }"
            >
              {{ serverStatus.ssl.active }}/{{ serverStatus.ssl.total }} 有效
            </strong>
            <span class="mini-metric__sub">
              <template v-if="serverStatus.ssl.expired > 0">{{ serverStatus.ssl.expired }} 已过期</template>
              <template v-else-if="serverStatus.ssl.expiring_soon > 0">{{ serverStatus.ssl.expiring_soon }} 即将到期</template>
              <template v-else-if="serverStatus.ssl.failed > 0">{{ serverStatus.ssl.failed }} 签发失败</template>
              <template v-else>状态正常</template>
            </span>
          </div>
        </div>
      </section>

      <!-- 两栏：左侧是「读」，右侧是「做」。
           改版前全部单列堆叠，1440px 屏上右侧空掉一半，且待评判入口
           被挤到页面最底部——它恰恰是最需要被立刻看到的。 -->
      <div class="grid">
        <div class="grid__main">
          <section v-if="data.due_tasks?.length" class="block">
            <h2 class="block__title">今日到期与逾期
              <RouterLink class="block__more" :to="{ path: areaPath('admin', '/todos'), query: { status: 0 } }">全部待办 →</RouterLink>
            </h2>
            <ul class="list">
              <li v-for="task in data.due_tasks" :key="task.id" class="row">
                <span class="row__title">{{ task.title }}</span>
                <span class="row__meta" :class="{ late: task.overdue }">{{ task.overdue ? '逾期 · ' : '' }}{{ formatDateTime(task.due_at) }}</span>
                <button class="link" type="button" :aria-label="'完成待办 ' + task.title"
                  :disabled="stale || completing.has(task.id)" @click="completeTask(task.id)">完成</button>
              </li>
            </ul>
          </section>
          <!-- 最近文章 -->
          <section class="block">
            <h2 class="block__title">
              最近文章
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
              最近动态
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
          <!-- 快捷入口：改版前是四个描边按钮，与「操作」语义不符——
               它们是导航而不是动作。改成带箭头的链接列表，更像一张索引。 -->
          <section class="block">
            <h2 class="block__title">快捷入口</h2>
            <ul class="quick">
              <li>
                <RouterLink class="quick__link" :to="areaPath('admin', '/posts/new')">
                  写文章 <span class="quick__arrow" aria-hidden="true">→</span>
                </RouterLink>
              </li>
              <li>
                <RouterLink class="quick__link" :to="areaPath('admin', '/shares/new')">
                  发动态 <span class="quick__arrow" aria-hidden="true">→</span>
                </RouterLink>
              </li>
              <li>
                <RouterLink class="quick__link" :to="areaPath('admin', '/todos')">
                  新建待办 <span class="quick__arrow" aria-hidden="true">→</span>
                </RouterLink>
              </li>
              <li>
                <RouterLink class="quick__link" :to="areaPath('admin', '/notes')">
                  记笔记 <span class="quick__arrow" aria-hidden="true">→</span>
                </RouterLink>
              </li>
              <li>
                <RouterLink class="quick__link" :to="areaPath('admin', '/shell')">
                  远程终端 <span class="quick__arrow" aria-hidden="true">→</span>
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
  </ContentPage>
</template>

<style scoped>
.late { color: var(--color-danger); }

.server-strip {
  padding: var(--space-4) var(--space-5);
  margin-bottom: var(--space-6);
}
.server-strip__head {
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
  gap: 0.85rem;
}
.mini-metric {
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
  padding: 0.65rem 0.8rem;
  border-radius: var(--radius-sm);
  background: var(--color-input);
  border: 1px solid var(--color-border-soft);
}
.mini-metric__label {
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}
.mini-metric__val {
  font-size: 1.05rem;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}
.mini-metric__sub {
  font-size: 0.72rem;
  color: var(--color-text-muted);
  font-variant-numeric: tabular-nums;
}
.is-ok { color: var(--color-ok); }
.is-warn { color: var(--color-warn); }
.is-danger { color: var(--color-danger); }
@media (max-width: 64rem) {
  .server-strip__grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
.head {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  justify-content: space-between;
  gap: 0.75rem;
  margin-bottom: 1.5rem;
}

.head .title {
  margin: 0;
}

.head__meta {
  margin: 0;
  font-size: var(--text-xs);
  color: var(--color-text-dim);
  font-variant-numeric: tabular-nums;
}

.stats {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: var(--grid-gutter);
  margin-bottom: var(--space-6);
}

.stat {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
  padding: var(--space-4) var(--space-5);
  transition:
    transform 0.18s ease,
    border-color 0.18s ease,
    box-shadow 0.18s ease;
}

.stat:hover {
  transform: translateY(-2px);
  box-shadow: var(--shadow-card-hover);
}

/* 数字是仪表盘上唯一需要「一眼读到」的信息，给它 2rem； */
.stat__value {
  font-size: 2rem;
  font-weight: 600;
  line-height: 1.15;
  letter-spacing: -0.02em;
  font-variant-numeric: tabular-nums;
}

.stat__label {
  font-size: var(--text-xs);
}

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
  .stats {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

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
  padding: 0.6rem 0.55rem;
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
  padding: 0.55rem 0.5rem;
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
</style>
