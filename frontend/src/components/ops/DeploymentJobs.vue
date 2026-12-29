<script setup lang="ts">
import { onMounted, onUnmounted, ref, shallowRef } from 'vue'
import { CalendarClock, ChevronDown, DownloadCloud, Play, RefreshCw, RotateCcw, Server } from '@lucide/vue'
import {
  checkRelease, fetchDeployment, fetchJobs, runBuiltin,
  type BuiltinJob, type BuiltinName, type DeploymentInfo, type ReleaseInfo, type ScheduledHttpJob, type JobEntry,
} from '../../api/system'
import { fetchCronLogs, runCronJobNow } from '../../api/platform'
import { useToast } from '../../composables/useToast'
import { useDialog } from '../../composables/useDialog'
import { areaPath } from '../../utils/nav'
import { formatDateTime } from '../../utils/format'
import { cadence, newer } from './plan'

const toast = useToast()
const dialog = useDialog()
const signal = new AbortController()
const loading = ref(false)
const checking = ref(false)
const error = ref('')
const busy = ref('')
const detailKey = ref('')
const customLoading = ref(false)
const deployment = shallowRef<DeploymentInfo>()
const release = shallowRef<ReleaseInfo>()
const jobs = shallowRef<BuiltinJob[]>([])
const custom = shallowRef<ScheduledHttpJob[]>([])
const logs = shallowRef<JobEntry[]>([])
const confirmations: Record<BuiltinName, string> = {
  checks: '检查服务和资源，清理超过保留期的运维日志。已启用的通知可能会发送。',
  certificates: '检查临期证书，符合自动续签条件时会向证书机构发起申请并按配置部署。',
  maintenance: '规整数据库并按当前保留规则清理过期会话、日志、监考快照和孤立文件。',
  webdav: '按当前 WebDAV 策略执行备份，并应用保留规则。',
  git: '立即归档有变更的仓库并上传到已配置的对象存储。未变更的仓库会跳过。',
}
type Job = BuiltinJob | ScheduledHttpJob
function key(job: Job) { return 'id' in job ? 'http-' + job.id : job.name }
function title(job: Job) { return 'title' in job ? job.title : job.name }
function latest(job: Job) {
  if ('history' in job) return job.history[0]
  if (!job.last_run_at) return
  return { at: job.last_run_at, success: job.last_status === 'ok' }
}
function running(job: Job) { return busy.value === key(job) || ('running' in job && job.running) }
function failed(job: Job) { return latest(job)?.success === false }
function successful(job: Job) { return latest(job)?.success === true }

async function load() {
  if (loading.value || signal.signal.aborted) return
  loading.value = true
  error.value = ''
  const [info, plan] = await Promise.allSettled([fetchDeployment(signal.signal), fetchJobs(signal.signal)])
  loading.value = false
  if (signal.signal.aborted) return
  if (info.status === 'fulfilled') deployment.value = info.value
  if (plan.status === 'fulfilled') {
    jobs.value = plan.value.jobs
    custom.value = plan.value.custom
  }
  if (info.status === 'rejected' || plan.status === 'rejected') error.value = '部分运维信息暂时无法读取，请刷新重试。'
}

async function check() {
  if (checking.value) return
  checking.value = true
  try {
    release.value = await checkRelease()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '查询版本失败，请稍后重试')
  } finally { checking.value = false }
}

async function show(job: Job) {
  const id = key(job)
  detailKey.value = detailKey.value === id ? '' : id
  if (!detailKey.value || !('id' in job)) return
  logs.value = []
  customLoading.value = true
  try {
    const entries = await fetchCronLogs(job.id)
    if (detailKey.value === id) logs.value = entries.map(e => ({
      at: e.created_at, trigger: e.trigger, success: e.success,
      detail: (e.http_code ? 'HTTP ' + e.http_code : '无响应') + ' · ' + e.duration_ms + ' ms',
    }))
  } catch {
    if (detailKey.value === id) toast.error('读取 HTTP 任务记录失败')
  } finally {
    if (detailKey.value === id) customLoading.value = false
  }
}

async function run(job: Job) {
  if (busy.value || running(job)) return
  const action = failed(job) ? '重试' : '执行'
  const ok = await dialog.confirm({
    title: action + '「' + title(job) + '」',
    message: 'id' in job ? '这会重新发送一次 HTTP 请求。请先确认目标服务可以安全地重复处理。' : confirmations[job.name],
    confirmText: '确认' + action, tone: 'warn',
  })
  if (!ok || busy.value) return
  busy.value = key(job)
  try {
    if ('id' in job) {
      const result = await runCronJobNow(job.id)
      if (result.success) toast.success('HTTP 任务执行成功')
      else toast.error('HTTP 任务失败，请查看运行记录')
    } else {
      toast.success((await runBuiltin(job.name)).detail)
    }
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '请求未完成，请核对运行记录')
  } finally {
    await load()
    if ('id' in job && detailKey.value === key(job)) {
      detailKey.value = ''
      await show(job)
    }
    busy.value = ''
  }
}

onMounted(load)
onUnmounted(() => signal.abort())
</script>

<template>
  <div class="overview">
    <section class="panel release-panel" aria-labelledby="ops-version">
      <header>
        <h2 id="ops-version"><DownloadCloud :size="18" aria-hidden="true" />部署版本</h2>
        <button class="button button--sm" type="button" :disabled="checking" @click="check">
          {{ checking ? '查询中…' : '从 GitHub 检查更新' }}
        </button>
      </header>
      <dl v-if="deployment">
        <div><dt>当前版本</dt><dd>{{ deployment.current }}</dd></div>
        <div><dt>可回滚版本</dt><dd>{{ deployment.previous ?? '暂无记录' }}</dd></div>
        <div>
          <dt>最近部署</dt>
          <dd>{{ deployment.status === 'success' ? '成功' : deployment.status === 'running' ? '进行中' : deployment.status === 'failed' ? '失败' : '暂无记录' }}</dd>
          <small v-if="deployment.updated_at">{{ formatDateTime(deployment.updated_at) }}</small>
        </div>
      </dl>
      <p v-if="deployment?.previous" class="muted">回滚会中断连接，并将内置数据库和业务文件恢复至升级前。请先核对快照、另存新数据，再到原部署目录执行 <code>./qingci.sh rollback --yes</code>。</p>
      <div v-if="release && deployment" class="notes" aria-live="polite">
        <strong>{{ newer(release.version, deployment.current) ? '可升级至' : '最新正式版' }} {{ release.version }}</strong>
        <a :href="release.url" target="_blank" rel="noopener noreferrer">查看发布页 ↗</a>
        <details v-if="release.notes"><summary>更新内容</summary><p>{{ release.notes }}</p></details>
        <small>查询于 {{ formatDateTime(release.checked_at) }} · 结果缓存 10 分钟</small>
      </div>
      <nav aria-label="关联运维功能">
        <RouterLink :to="areaPath('admin', '/server')"><Server :size="15" />资源与慢查询</RouterLink>
        <RouterLink :to="areaPath('admin', '/backup')">备份与恢复</RouterLink>
        <RouterLink :to="areaPath('admin', '/certs')">证书管理</RouterLink>
      </nav>
    </section>

    <section class="panel" aria-labelledby="ops-jobs">
      <header>
        <h2 id="ops-jobs"><CalendarClock :size="18" aria-hidden="true" />定时任务</h2>
        <div class="actions">
          <RouterLink :to="{ path: areaPath('admin', '/tools'), query: { tab: 'cron' } }">管理 HTTP 任务</RouterLink>
          <button class="button button--sm" type="button" :disabled="loading" @click="load">
            <RefreshCw :size="14" aria-hidden="true" />{{ loading ? '刷新中' : '刷新' }}
          </button>
        </div>
      </header>
      <p v-if="error" role="alert">{{ error }}</p>
      <article v-for="job in [...jobs, ...custom]" :key="key(job)">
        <div class="row">
          <div class="description">
            <strong>{{ title(job) }}</strong>
            <small>{{ 'id' in job ? 'HTTP · ' : '' }}{{ cadence(job) }}</small>
          </div>
          <div class="last" aria-live="polite">
            <span :class="{ failed: !running(job) && failed(job), good: !running(job) && successful(job) }">
              {{ running(job) ? '运行中' : failed(job) ? '上次失败' : successful(job) ? '执行成功' : '暂无记录' }}
            </span>
            <small v-if="latest(job)">{{ formatDateTime(latest(job)?.at) }}</small>
          </div>
          <div class="actions">
            <button type="button" class="button button--sm" :aria-expanded="detailKey === key(job)" @click="show(job)">
              记录 <ChevronDown :size="14" aria-hidden="true" />
            </button>
            <button class="button button--sm" type="button" :class="{ 'button--primary': failed(job) }"
              :disabled="!!busy || running(job) || ('available' in job && !job.available)" @click="run(job)">
              <component :is="failed(job) ? RotateCcw : Play" :size="13" aria-hidden="true" />
              {{ failed(job) ? '重试' : '执行' }}
            </button>
          </div>
        </div>
        <div v-if="detailKey === key(job)" class="history">
          <p v-if="'id' in job && customLoading">正在读取记录…</p>
          <p v-else-if="!('history' in job ? job.history : logs).length">暂无执行记录</p>
          <div v-for="(entry, i) in ('history' in job ? job.history : logs)" :key="i" class="history-row">
            <time :datetime="entry.at">{{ formatDateTime(entry.at) }}</time>
            <span :class="entry.success ? 'good' : 'failed'">{{ entry.trigger === 'manual' ? '手动' : '自动' }} · {{ entry.success ? '成功' : '失败' }}</span>
            <span>{{ entry.detail }}</span>
          </div>
        </div>
      </article>
    </section>
  </div>
</template>

<style scoped>
.overview { display:grid; gap:var(--grid-gutter); font-size:var(--text-sm) }
.panel { min-width:0; padding:clamp(1rem,2vw,1.5rem); border:1px solid var(--color-border-soft); border-radius:var(--radius-md); background:var(--color-surface) }
.release-panel code { display:inline-block; white-space:nowrap }
header,.actions,h2,nav,nav a { display:flex; align-items:center; gap:.65rem; flex-wrap:wrap }
header { justify-content:space-between; padding-bottom:1rem }
h2 { font-size:var(--text-base); margin:0 }
a,h2 svg,dd { color:var(--color-accent) }
dl { display:grid; grid-template-columns:repeat(3,minmax(0,1fr)); gap:1rem; margin:.35rem 0 1rem }
dd { font-size:var(--text-lg); margin:.25rem 0; font-weight:600 }
nav { padding-top:1rem; gap:1rem }
p,dt,small,time { color:var(--color-text-muted); font-size:var(--text-xs); line-height:1.65; margin:0 }
small { display:block; margin-top:.18rem }
.notes,article { border-top:1px solid var(--color-border-soft); padding:1rem 0; overflow-wrap:anywhere }
.notes { margin-top:1rem }
.notes a { margin-left:1rem }
.notes p { white-space:pre-wrap; max-height:18rem; overflow:auto }
summary { cursor:pointer; margin:.75rem 0 }
article:last-child { padding-bottom:0 }
.row { display:grid; grid-template-columns:1.05fr 1fr auto; align-items:center; gap:1rem }
.history { margin-top:.75rem; padding:.6rem .85rem; border-left:2px solid var(--color-border); max-height:19rem; overflow:auto }
.history-row { display:flex; flex-wrap:wrap; align-items:baseline; gap:.25rem .85rem; padding:.4rem 0; font-size:var(--text-xs) }
[aria-expanded=true] svg { transform:rotate(180deg) }
.good { color:var(--color-ok) }
.failed,[role=alert] { color:var(--color-danger) }
@media(max-width:650px) {
  dl { grid-template-columns:1fr 1fr }
  dl div:last-child { grid-column:1/-1 }
  .row { grid-template-columns:minmax(0,1fr) minmax(0,1fr); gap:.65rem }
  .row .actions { grid-column:1/-1; justify-content:flex-end }
  .last { text-align:right }
}
</style>
