<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { ChartNoAxesColumn, History } from '@lucide/vue'
import { fetchSessions } from '../api/auth'
import { fetchStaticSites, fetchTrafficSummary, type TrafficSummary } from '../api/platform'
import type { Dashboard } from '../api/types'
import { useAdminHealth } from '../stores/adminHealth'
import { areaPath } from '../utils/nav'
import { formatDateTime } from '../utils/format'

const props = defineProps<{ data: Dashboard; version: number }>()
const health = useAdminHealth()
const traffic = ref<TrafficSummary>()
const buckets = computed(() => traffic.value?.hourly ?? [])
const peak = computed(() => Math.max(1, ...buckets.value.map(h => h.count)))
const count = computed(() => buckets.value.reduce((sum,h) => sum + h.count, 0))
function mean(key: 'errors' | 'latency_ms', unit: string) {
  if (!count.value || buckets.value.some(h => h[key] == null)) return '—'
  const avg = buckets.value.reduce((sum,h) => sum + h[key]!, 0) / count.value
  return (avg * (key === 'errors' ? 100 : 1)).toFixed(1) + unit
}
type Entry = { text: string; time: string | null; path: string }
const activity = ref<Entry[]>([])
const recent = computed(() => [
  ...activity.value,
  ...props.data.recent_posts.filter(p => p.status === 1 && p.published_at && Date.parse(p.published_at) <= Date.now())
    .map(p => ({ text: '发布 · ' + p.title, time: p.published_at, path: '/posts/' + p.id })),
  ...(health.backups ?? []).map(b => ({ text: '备份 · ' + (b.status === 'success' ? '成功' : '失败'), time: b.created_at, path: '/backup' })),
  ...(health.history ?? []).map(h => ({ text: '告警 · ' + h.subject, time: h.created_at, path: '/ops' })),
].filter(e => e.time).sort((a,b) => Date.parse(b.time!) - Date.parse(a.time!)).slice(0,5))

watch(() => props.version, async (_, __, cleanup) => {
  let stale = false
  cleanup(() => { stale = true })
  const [summary, sites, sessions] = await Promise.allSettled([fetchTrafficSummary(), fetchStaticSites(), fetchSessions()])
  if (stale) return
  traffic.value = summary.status === 'fulfilled' ? summary.value : undefined
  activity.value = [
    ...(sites.status === 'fulfilled' ? sites.value : []).map(s => ({ text: '部署 · ' + s.name, time: s.last_deployed_at, path: '/sites' })),
    ...(sessions.status === 'fulfilled' ? sessions.value.items : []).map(s => ({ text: s.current ? '登录 · 当前设备' : '登录 · 其他设备', time: s.created_at, path: '/security' })),
  ]
}, { immediate: true })
</script>
<template>
  <div class="insights">
    <section class="card">
      <header><ChartNoAxesColumn :size="18" aria-hidden="true" />网关流量 · 近 24 小时</header>
      <template v-if="traffic">
        <div class="numbers">
          <span>请求 <strong>{{ count.toLocaleString() }}</strong></span>
          <span>错误率 <strong>{{ mean('errors','%') }}</strong></span>
          <span>平均耗时 <strong>{{ mean('latency_ms',' ms') }}</strong></span>
        </div>
        <div class="bars" aria-label="每小时请求量">
          <i v-for="h in buckets" :key="h.hour" :style="{height: (100 * h.count / peak) + '%'}"
            :title="formatDateTime(h.hour.replace(' ', 'T') + ':00Z') + ' · ' + h.count + ' 次'" />
        </div>
        <small>按整点统计，含当前小时 · 4xx / 5xx 计为错误</small>
        <small>本次采集开始于 {{ formatDateTime(traffic.started_at) }}</small>
      </template>
      <p v-else>暂无流量数据</p>
    </section>
    <section class="card">
      <header><History :size="18" aria-hidden="true" />最近活动</header>
      <RouterLink v-for="(e,i) in recent" :key="i" :to="areaPath('admin', e.path)">
        <span>{{ e.text }}</span><small>{{ formatDateTime(e.time!) }}</small>
      </RouterLink>
      <p v-if="!recent.length">暂无活动记录</p>
    </section>
  </div>
</template>
<style scoped>
.insights { display:grid; grid-template-columns:repeat(2,minmax(0,1fr)); gap:var(--grid-gutter); margin-bottom:var(--space-6); }
section { padding:var(--space-4) var(--space-5); min-width:0; }
header svg { color:var(--color-accent); }
header { display:flex; align-items:center; gap:.5rem; font-weight:600; margin-bottom:.7rem; }
.numbers,a { display:flex; gap:.4rem; justify-content:space-between; align-items:center; font-size:var(--text-sm); }
.numbers { flex-wrap:wrap; }
.numbers span,small { color:var(--color-text-muted); }
strong { color:var(--color-text); font-variant-numeric:tabular-nums; }
small { display:block; flex-shrink:0; font-size:var(--text-xs); }
a { padding-block:.3rem; }
a:hover { color:var(--color-accent); }
a span { overflow:hidden; white-space:nowrap; text-overflow:ellipsis; }
.bars { display:flex; align-items:end; height:4.5rem; margin:.65rem 0; gap:1%; }
i { flex:1; min-height:2px; background:var(--color-accent); opacity:.65; border-radius:3px 3px 0 0; }
i:hover { opacity:1; }
@media(prefers-reduced-motion:no-preference) {
  i { transform-origin:bottom; animation:bar-in .45s var(--ease-out) backwards; transition:opacity .16s; }
}
@keyframes bar-in { from { transform:scaleY(0); } }
@media(max-width: 68rem) { .insights { grid-template-columns:minmax(0,1fr); } }
</style>
