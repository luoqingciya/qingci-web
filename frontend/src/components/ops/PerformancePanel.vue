<script setup lang="ts">
import { computed, ref, shallowRef } from 'vue'
import { Activity, Pause, Play, RefreshCw } from '@lucide/vue'
import { fetchPerformance, type PerformanceReport } from '../../api/performance'
import { fetchServerStatus, type ServerStatus } from '../../api/system'
import { fetchSearchStatus, type SearchStatus } from '../../api/search'
import { useVisiblePolling } from '../../composables/useVisiblePolling'
import PageState from '../PageState.vue'

const automatic = ref(true)
const report = shallowRef<PerformanceReport>()
const server = shallowRef<ServerStatus>()
const search = shallowRef<SearchStatus>()
const error = ref('')
const { pending, refresh } = useVisiblePolling(automatic, 30000, async signal => {
  const [perf, host, index] = await Promise.allSettled([
    fetchPerformance(signal), fetchServerStatus(signal), fetchSearchStatus(signal),
  ])
  if (signal.aborted) return
  if (perf.status === 'rejected') {
    error.value = report.value ? '刷新失败，仍展示上次采样。' : '暂时无法读取性能数据'
    return
  }
  report.value = perf.value
  server.value = host.status === 'fulfilled' ? host.value : undefined
  search.value = index.status === 'fulfilled' ? index.value : undefined
  error.value = server.value && search.value ? '' : '部分服务未返回采样，缺失项显示为横线。'
})
const metric = ref<'count'|'errors'|'limited'>('count')
const curves = [['count','请求'],['errors','5xx'],['limited','限流']] as const
const peak = computed(() => Math.max(1, ...(report.value?.series.map(p => p[metric.value]) ?? [])))
const selected = ref<number | null>(null)
const series = computed(() => report.value?.series ?? [])
const selectedPoint = computed(() => series.value.find(point => point.at === selected.value))
const total = computed(() => series.value.reduce((n, point) => n + point[metric.value], 0))
const metricLabel = computed(() => curves.find(c => c[0] === metric.value)?.[1])
function leaveChart(event: PointerEvent) {
  if (event.pointerType === 'mouse') selected.value = null
}
function moveCursor(event: KeyboardEvent) {
  if (event.key === 'Escape') { selected.value = null; return }
  const points = series.value
  const index = selectedPoint.value ? points.indexOf(selectedPoint.value) : points.length - 1
  const move = { ArrowLeft: index - 1, ArrowRight: index + 1, Home: 0, End: points.length - 1 }
  if (!Object.hasOwn(move, event.key)) return
  event.preventDefault()
  selected.value = points[Math.max(0, Math.min(move[event.key as keyof typeof move], points.length - 1))]?.at ?? null
}
const docs = computed(() => Object.values(search.value?.indexes ?? {}).reduce((n, index) => n + index.numberOfDocuments, 0))
const stamp = (ms: number) => new Date(ms).toLocaleTimeString('zh-CN',{hour:'2-digit', minute:'2-digit'})
const ms = (n?: number|null) => n == null ? '—' : Number(n.toFixed(1)) + ' ms'
const pct = (n?: number|null) => n == null ? '—' : n.toFixed(1) + '%'
const bytes = (n?: number|null) => n == null ? '—' : n >= 1048576 ? (n/1048576).toFixed(1)+' MiB' : (n/1024).toFixed(1)+' KiB'
const percent = (n:number, count:number) => count ? pct(n/count*100) : '—'
const measures = [['lcp','最大内容绘制'],['inp','交互响应'],['cls','布局偏移']] as const
const summary = computed(() => {
  const r=report.value
  if (!r) return []
  return [
    ['每秒请求',r.qps.toFixed(2),'上一完整分钟'],
    ['平均响应',r.requests.n ? ms(r.requests.mean) : '—',r.requests.n + ' 次请求'],
    ['P95 延迟',ms(r.requests.p95),'P99  ' + ms(r.requests.p99)],
    ['服务错误率',percent(r.errors,r.requests.n),r.errors + ' 次 5xx'],
  ]
})
</script>

<template>
  <section class="performance" aria-label="性能监控" :aria-busy="pending">
    <header>
      <div><h2><Activity :size="20" aria-hidden="true" /> 性能监控</h2>
        <p class="muted" v-if="report">{{ stamp(Date.parse(report.sampled_at)) }} 更新 · {{ automatic ? '每 30 秒刷新' : '已暂停' }}</p>
      </div>
      <div class="actions">
        <button type="button" class="link" @click="automatic = !automatic">
          <component :is="automatic ? Pause : Play" :size="15" aria-hidden="true" />{{ automatic ? '暂停' : '继续' }}
        </button>
        <button type="button" class="link" :disabled="pending" @click="refresh"><RefreshCw :size="15" aria-hidden="true" />刷新</button>
      </div>
    </header>
    <PageState v-if="!report" :kind="error ? 'error' : 'loading'" :title="error || '正在读取性能数据'" action-label="重试" @action="refresh" />
    <template v-else>
      <p v-if="error" role="status" class="warning">{{ error }}</p>
      <dl class="kpi">
        <div v-for="[label,value,hint] in summary" :key="label">
          <dt>{{ label }}</dt><dd>{{ value }}</dd><small>{{ hint }}</small>
        </div>
      </dl>
      <header>
        <h3>近 60 分钟</h3>
        <div class="actions"><button v-for="[key,label] in curves" :key="key" type="button" class="link" :aria-pressed="metric === key" @click="metric = key">{{ label }}</button></div>
      </header>
      <figure>
        <div class="bars" role="slider" tabindex="0" aria-valuemin="1" :aria-valuemax="series.length"
          :aria-label="metricLabel + '每分钟趋势'" :aria-valuenow="selectedPoint ? series.indexOf(selectedPoint) + 1 : series.length"
          :aria-valuetext="selectedPoint ? stamp(selectedPoint.at * 1000) + ' · ' + selectedPoint[metric] + ' 次' : '共 ' + total + ' 次'"
          @focus="selected ??= series.at(-1)?.at ?? null" @blur="selected = null" @keydown="moveCursor"
          @pointerleave="leaveChart">
          <div v-for="point in series" :key="point.at" :class="{ selected: point === selectedPoint }"
            @pointerenter="selected = point.at" @click="selected = point.at">
            <i v-if="point[metric]" :style="{ height: point[metric] / peak * 100 + '%' }"></i>
          </div>
        </div>
        <figcaption><span>一小时前</span>
          <span v-if="selectedPoint">{{ stamp(selectedPoint.at * 1000) }} · {{ metricLabel }} {{ selectedPoint[metric] }} 次</span>
          <span v-else>合计 {{ total }} 次 · 峰值 {{ total ? peak : 0 }} 次/分</span>
          <span>现在</span>
        </figcaption>
      </figure>
      <p class="muted note">统计当前 Rust 进程的请求，排除探活和本页轮询。分位数取耗时区间上界，重启后重新累计。</p>
      <div class="sections">
        <section><h3>前台体验 <small>近 60 分钟 · P75</small></h3>
          <dl>
            <div v-for="[key,label] in measures" :key="key"><dt>{{ label }} · {{ key.toUpperCase() }} <small>{{ report[key].n }} 个样本</small></dt>
              <dd>{{ key === 'cls' ? (report.cls.p75 == null ? '—' : report.cls.p75/1000) : ms(report[key].p75) }}</dd></div>
            <div><dt>资源加载失败</dt><dd>{{ report.assets }} 次</dd></div>
          </dl>
        </section>
        <section><h3>{{ report.gateway.driver }} <small>最近最多 500 条日志</small></h3>
          <dl>
            <div><dt>当前活动连接</dt><dd>{{ report.gateway.active ?? '—' }}</dd></div>
            <div><dt>请求 P95</dt><dd>{{ ms(report.gateway.timing?.total.p95) }}</dd></div>
            <div><dt>上游 P95</dt><dd>{{ ms(report.gateway.timing?.upstream.p95) }}</dd></div>
            <div><dt>限流 / 拒绝 <small>近 60 分钟</small></dt><dd>{{ report.limited }} / {{ report.denied }}</dd></div>
          </dl>
        </section>
        <section><h3>数据库</h3><dl>
          <div><dt>连接池 · 在用 / 上限</dt><dd>{{ Math.max(0,report.pool.size-report.pool.idle) }} / {{ report.pool.max }}</dd></div>
          <div><dt>缓冲池命中率</dt><dd>{{ pct(server?.database.buffer_pool_hit_rate) }}</dd></div>
          <div><dt>慢查询 · MySQL 启动以来</dt><dd>{{ server?.database.slow_queries ?? '—' }}</dd></div>
          <div><dt>无索引的表</dt><dd>{{ report.database?.unindexed ?? '—' }}</dd></div>
        </dl></section>
        <section><h3>搜索与站点缓存</h3><dl>
          <div><dt>搜索索引</dt><dd>{{ !search ? '—' : !search.enabled ? '未开启' : search.available ? docs + ' 份文档' : '不可用' }}</dd></div>
          <div><dt>搜索 P95</dt><dd>{{ ms(report.search.p95) }}</dd></div>
          <div><dt>启动配置命中率 / 淘汰</dt><dd>{{ percent(report.cache.hits, report.cache.hits+report.cache.misses) }} / {{ report.cache.evictions }}</dd></div>
          <div><dt>配置 / 图片缓存</dt><dd>{{ bytes(report.cache.bytes) }} / {{ bytes(report.cache.image_bytes) }}</dd></div>
        </dl></section>
        <section><h3>服务器 <RouterLink to="/server" class="link">历史趋势</RouterLink></h3><dl>
          <div><dt>CPU</dt><dd>{{ pct(server?.cpu.usage_percent) }}</dd></div>
          <div><dt>内存</dt><dd>{{ pct(server?.container_limits?.memory_usage_percent ?? server?.memory.usage_percent) }}</dd></div>
          <div><dt>磁盘最高占用</dt><dd>{{ server?.disks.length ? pct(Math.max(...server.disks.map(d=>d.usage_percent))) : '—' }}</dd></div>
          <div v-for="p in server?.top_processes.slice(0,4)" :key="p.pid"><dt>{{ p.name }} <small>PID {{ p.pid }}</small></dt><dd>{{ bytes(p.memory_bytes) }}</dd></div>
        </dl></section>
        <section><h3>证书与防护 <RouterLink to="/certs" class="link">管理证书</RouterLink></h3><dl>
          <div><dt>最近证书到期</dt><dd>{{ report.database?.cert_days == null ? '—' : report.database.cert_days < 0 ? '已有过期证书' : report.database.cert_days + ' 天' }}</dd></div>
          <div><dt>即将到期 / 签发失败</dt><dd>{{ server?.ssl.expiring_soon ?? '—' }} / {{ report.database?.cert_failures ?? '—' }}</dd></div>
          <div><dt>访问封禁</dt><dd><RouterLink class="link" :to="{query:{tab:'requests'}}">{{ report.bans }} 个 IP</RouterLink></dd></div>
          <div><dt>登录封禁</dt><dd><RouterLink class="link" :to="{query:{tab:'protection'}}">{{ report.database?.login_bans ?? '—' }} 个 IP</RouterLink></dd></div>
        </dl></section>
      </div>
    </template>
  </section>
</template>
<style scoped>
.performance {font-variant-numeric:tabular-nums; min-width:0;}
header,h2,h3,figcaption,.actions,dl:not(.kpi) div {display:flex;align-items:center;justify-content:space-between;gap:.65rem;flex-wrap:wrap}
h2,h3,dl,dd,figure,p {margin:0}
h2 {justify-content:flex-start;font-size:1.2rem}
h2 svg,h3 .link,.kpi dd {color:var(--color-accent)}
h3 {font-size:1rem}
h3 a,small,figcaption,.muted,dt {font-size:.83rem;font-weight:400;color:var(--color-text-muted)}
.muted {margin-top:.45rem}
.actions button {display:flex;align-items:center;justify-content:center;gap:.3rem;min-width:44px;min-height:44px}
.actions [aria-pressed=false]{color:var(--color-text-muted)}
.actions [aria-pressed=true]{box-shadow:inset 0 -2px currentColor}
.kpi,.sections {display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:1.2rem;padding:1.4rem 0;margin:1rem 0;border-block:1px solid var(--color-border)}
.kpi dd {font-size:clamp(1.2rem,2.1vw,1.9rem);font-weight:600;line-height:1.6}
.bars {height:8.5rem;display:flex;gap:clamp(1px,.3vw,5px);background:repeating-linear-gradient(to bottom, var(--color-border) 0 1px, transparent 1px 25%);margin:.6rem 0}
.bars div {flex:1;display:flex;align-items:end}
.bars i {display:block;min-height:3px;width:100%;border-radius:4px 4px 0 0;background:linear-gradient(var(--color-accent),color-mix(in srgb,var(--color-accent) 42%,transparent))}
.bars div.selected {background:color-mix(in srgb,var(--color-accent) 18%,transparent)}
.bars div.selected i {background:var(--color-accent)}
.note {margin-block:1rem;line-height:1.65}
.sections {padding:0;grid-template-columns:repeat(2,minmax(0,1fr));column-gap:clamp(1.5rem,4vw,3.8rem);row-gap:0;border:0}
.sections section {padding:1.25rem 0;border-top:1px solid var(--color-border);min-width:0}
.sections dl {margin-top:.7rem}
.sections dl div {min-height:2.35rem;line-height:1.55;padding:.28rem 0}
.sections dd {font-size:.9rem;overflow-wrap:anywhere}
.warning {color:var(--color-warn)}
@media(max-width: 56rem){.kpi{grid-template-columns:1fr 1fr}.sections{grid-template-columns:1fr}}
@media(prefers-reduced-motion:no-preference){.bars i{transition:height .2s var(--ease-out)}}
</style>
