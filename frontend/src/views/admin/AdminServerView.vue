<script setup lang="ts">
import { lowDisk } from '../../utils/serverAlerts'
/**
 * 后台服务器状态监控页（底层系统指标由 Rust `qingci_accel` / `sysinfo` 实时采集）。
 */
import { useChart, readChartTheme, type ChartOption } from '../../composables/useEcharts'
import { computed, onMounted, onUnmounted, ref, shallowRef, watch } from 'vue'

import {
  fetchServerHistory,
  type ServerHistoryPoint,
  type ServerStatus,
} from '../../api/system'
import ContentPage from '../../components/ContentPage.vue'
import PageHeader from '../../components/PageHeader.vue'
import PageState from '../../components/PageState.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { useVisiblePolling } from '../../composables/useVisiblePolling'
import { useAdminHealth } from '../../stores/adminHealth'
import { formatDateTime } from '../../utils/format'
import { areaPath } from '../../utils/nav'

const MAX_SAMPLES = 30
const POLL_INTERVAL_MS = 5000

const loading = ref(true)
const refreshing = ref(false)
const error = ref<string | null>(null)
const status = shallowRef<ServerStatus | null>(null)
const autoRefresh = ref(true)
const health = useAdminHealth()
let disposed = false
let pending = false

const chartEl = ref<HTMLElement | null>(null)

const live = shallowRef<ServerHistoryPoint[]>([])
const seriesGroups = ['资源', '数据库', '网络'] as const
const group = ref<(typeof seriesGroups)[number]>('资源')
let lastCounter: { uptime: number; slow: number } | undefined

const trendMode = ref<'live' | '24h'>('live')
const history24h = shallowRef<ServerHistoryPoint[]>([])
const loading24h = ref(false)
let historyRequest: AbortController | undefined
let historyRefreshed = 0

async function load24hHistory(signal: AbortSignal): Promise<void> {
  loading24h.value = true
  try {
    const res = await fetchServerHistory(1440, signal)
    if (signal.aborted) return
    history24h.value = res.points
    historyRefreshed = Date.now()
  } catch {
    if (!signal.aborted) trendMode.value = 'live'
  } finally {
    if (!signal.aborted) loading24h.value = false
  }
}

watch(trendMode, (mode, _, onCleanup) => {
  if (mode === '24h') {
    const controller = new AbortController()
    historyRequest = controller
    onCleanup(() => {
      controller.abort()
      historyRequest = undefined
      loading24h.value = false
    })
    void load24hHistory(controller.signal)
  }
})

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B'
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`
}

function formatRate(bytesPerSec: number): string {
  if (!Number.isFinite(bytesPerSec) || bytesPerSec <= 0) return '0 B/s'
  if (bytesPerSec < 1024) return `${bytesPerSec.toFixed(0)} B/s`
  if (bytesPerSec < 1024 * 1024) return `${(bytesPerSec / 1024).toFixed(1)} KB/s`
  return `${(bytesPerSec / (1024 * 1024)).toFixed(2)} MB/s`
}

function formatUptime(secs: number): string {
  const days = Math.floor(secs / 86400)
  const hours = Math.floor((secs % 86400) / 3600)
  const mins = Math.floor((secs % 3600) / 60)
  const parts: string[] = []
  if (days > 0) parts.push(`${days} 天`)
  if (hours > 0) parts.push(`${hours} 小时`)
  parts.push(`${mins} 分钟`)
  return parts.join(' ')
}

function usageClass(pct: number, warn = 75, danger = 90): string {
  if (pct >= danger) return 'is-danger'
  if (pct >= warn) return 'is-warn'
  return 'is-ok'
}

const rootDisk = computed(() => {
  const list = status.value?.disks ?? []
  return list.find((d) => d.mount_point === '/') ?? list[0] ?? null
})

function pushSample(s: ServerStatus): void {
  const db = s.database
  const uptime = db.uptime_seconds
  const slow = db.slow_queries
  const delta = lastCounter && slow != null && uptime != null && uptime >= lastCounter.uptime
    && slow >= lastCounter.slow && uptime - lastCounter.uptime <= 15 ? slow - lastCounter.slow : null
  lastCounter = slow == null || uptime == null ? undefined : { uptime, slow }
  live.value = [...live.value.slice(1 - MAX_SAMPLES), {
    timestamp: s.collected_at,
    epoch: Math.floor(Date.parse(s.collected_at) / 1000),
    cpu_percent: s.cpu.usage_percent,
    memory_percent: s.container_limits?.memory_usage_percent ?? s.memory.usage_percent,
    disk_percent: rootDisk.value?.usage_percent ?? null,
    load_one: s.load_avg.one,
    rx_bytes_per_sec: s.network_total.rx_bytes_per_sec,
    tx_bytes_per_sec: s.network_total.tx_bytes_per_sec,
    database: db.threads_connected == null ? null : {
      connections: db.threads_connected,
      usage_percent: db.connection_usage_percent ?? 0,
      slow_queries_delta: delta,
    },
  }]
}

const minute = new Intl.DateTimeFormat('zh-CN', { hour12: false, hour: '2-digit', minute: '2-digit' })
const second = new Intl.DateTimeFormat('zh-CN', { hour12: false, hour: '2-digit', minute: '2-digit', second: '2-digit' })
const samples = computed(() => trendMode.value === '24h' ? history24h.value : live.value)
const recentSlow = computed(() => {
  const deltas = samples.value.flatMap(point => point.database?.slow_queries_delta == null ? [] : [point.database.slow_queries_delta])
  return deltas.length ? deltas.reduce((n, next) => n + next, 0) : '—'
})

const chartOption = computed<ChartOption>(() => {
  const theme = readChartTheme()
  const time = trendMode.value === '24h' ? minute : second
  const labels = samples.value.map(point => Number.isFinite(point.epoch) ? time.format(point.epoch * 1000) : '—')
  const resource = group.value === '资源'
  const database = group.value === '数据库'
  const line = (name: string, color: string, select: (point: ServerHistoryPoint) => number | null, yAxisIndex = 0) => ({
    name, color, type: 'line' as const, yAxisIndex, showSymbol: labels.length <= 2,
    lineStyle: { width: 1.8 }, data: samples.value.map(select),
  })
  const axis = { type: 'value' as const, min: 0, axisLabel: { color: theme.muted, fontSize: 11 },
    nameTextStyle: { color: theme.muted, fontSize: 11 } }
  return {
    animation: false,
    tooltip: { trigger: 'axis', confine: true, renderMode: 'richText', backgroundColor: theme.surface, borderColor: theme.border,
      textStyle: { color: theme.text, fontSize: 12 } },
    legend: { top: 0, itemWidth: 12, itemGap: 10, textStyle: { color: theme.muted, fontSize: 11 } },
    grid: { top: 64, left: 42, right: resource || database ? 44 : 16, bottom: 26 },
    xAxis: { type: 'category', boundaryGap: labels.length <= 1, data: labels,
      axisLine: { lineStyle: { color: theme.border } }, axisLabel: { color: theme.muted, fontSize: 11 } },
    yAxis: [
      { ...axis, name: resource ? '%' : database ? '连接数' : 'KB/s', max: resource ? 100 : undefined,
        minInterval: database ? 1 : undefined, splitLine: { lineStyle: { color: theme.border } } },
      { ...axis, show: resource || database, name: resource ? '负载' : '慢查询', minInterval: database ? 1 : undefined,
        splitLine: { show: false } },
    ],
    series: resource ? [
      line('CPU %', theme.accent, p => p.cpu_percent),
      line('内存 %', theme.ok, p => p.memory_percent),
      line('磁盘 %', '#7eb7e8', p => p.disk_percent),
      line('1 分钟负载', '#c89ff0', p => p.load_one, 1),
    ] : database ? [
      line('连接数', '#7eb7e8', p => p.database?.connections ?? null),
      line('新增慢查询', theme.danger, p => p.database?.slow_queries_delta ?? null, 1),
    ] : [
      line('下行 KB/s', '#7eb7e8', p => Number((p.rx_bytes_per_sec / 1024).toFixed(2))),
      line('上行 KB/s', theme.danger, p => Number((p.tx_bytes_per_sec / 1024).toFixed(2))),
    ],
  }
})
useChart(chartEl, chartOption)

async function load(silent = false): Promise<void> {
  if (pending || disposed) return
  pending = true
  if (silent && status.value) {
    refreshing.value = true
  } else {
    loading.value = true
  }
  if (!silent) error.value = null
  try {
    const result = await health.readServer()
    if (disposed) return
    status.value = result
    error.value = null
    pushSample(result)
    if (historyRequest && !loading24h.value && (!silent || Date.now() - historyRefreshed >= 60_000)) {
      void load24hHistory(historyRequest.signal)
    }
  } catch (err) {
    const msg = err instanceof Error ? err.message : '加载服务器状态失败'
    if (!status.value) error.value = msg
  } finally {
    pending = false
    loading.value = false
    refreshing.value = false
  }
}

useVisiblePolling(autoRefresh, POLL_INTERVAL_MS, () => void load(true))

onMounted(() => {
  setPageMeta({ title: '服务器状态' })
})

onUnmounted(() => {
  disposed = true
})
</script>

<template>
  <ContentPage area="admin">

    <PageHeader title="服务器状态">
      <div class="header-actions">
        <label class="poll-toggle">
          <input v-model="autoRefresh" type="checkbox" />
          <span>每 5 秒自动刷新</span>
        </label>
        <button class="button button--sm" type="button" :disabled="loading || refreshing" @click="load(true)">
          {{ refreshing ? '刷新中…' : '立即刷新' }}
        </button>
      </div>
    </PageHeader>

    <PageState v-if="loading && !status" kind="loading" title="正在采集服务器指标" />
    <PageState
      v-else-if="error && !status"
      kind="error"
      title="获取服务器状态失败"
      :description="error"
      action-label="重试"
      @action="load(false)"
    />

    <template v-else-if="status">
      <p class="muted meta-line">
        采集引擎：Rust <code>qingci_accel</code>（{{ status.app.accel.version || '—' }}）
        · 最近采集：{{ formatDateTime(status.collected_at) }}
        <span v-if="status.host.in_container" class="pill pill--info">容器环境</span>
        <span
          v-if="status.container_limits?.memory_limit_bytes"
          class="pill pill--info"
        >
          cgroup {{ status.container_limits.cgroup_version }} 限额：{{ formatBytes(status.container_limits.memory_limit_bytes) }}
          <template v-if="status.container_limits.cpu_quota_cores">
            / {{ status.container_limits.cpu_quota_cores }} vCPU
          </template>
        </span>
      </p>

      <!-- 顶部 4 张 KPI 卡片 -->
      <section class="kpi-grid">
        <div class="card kpi">
          <div class="kpi__head">
            <span class="kpi__label">CPU 使用率</span>
            <strong class="kpi__value" :class="usageClass(status.cpu.usage_percent)">
              {{ status.cpu.usage_percent.toFixed(1) }}%
            </strong>
          </div>
          <div class="meter">
            <div
              class="meter__bar"
              :class="usageClass(status.cpu.usage_percent)"
              :style="{ width: `${Math.min(100, status.cpu.usage_percent)}%` }"
            />
          </div>
          <p class="kpi__sub">
            {{ status.cpu.physical_cores }} 物理核 / {{ status.cpu.logical_cores }} 逻辑核
            <template v-if="status.cpu.frequency_mhz > 0"> · {{ status.cpu.frequency_mhz }} MHz</template>
          </p>
        </div>

        <div class="card kpi">
          <div class="kpi__head">
            <span class="kpi__label">
              {{ status.container_limits?.memory_usage_percent != null ? '容器内存配额' : '内存使用率' }}
            </span>
            <strong
              class="kpi__value"
              :class="usageClass(status.container_limits?.memory_usage_percent ?? status.memory.usage_percent)"
            >
              {{ (status.container_limits?.memory_usage_percent ?? status.memory.usage_percent).toFixed(1) }}%
            </strong>
          </div>
          <div class="meter">
            <div
              class="meter__bar"
              :class="usageClass(status.container_limits?.memory_usage_percent ?? status.memory.usage_percent)"
              :style="{ width: `${Math.min(100, status.container_limits?.memory_usage_percent ?? status.memory.usage_percent)}%` }"
            />
          </div>
          <p class="kpi__sub">
            <template v-if="status.container_limits?.memory_limit_bytes && status.container_limits?.memory_usage_bytes != null">
              {{ formatBytes(status.container_limits.memory_usage_bytes) }} / {{ formatBytes(status.container_limits.memory_limit_bytes) }}
              （宿主机 {{ status.memory.usage_percent.toFixed(0) }}%）
            </template>
            <template v-else>
              {{ formatBytes(status.memory.used_bytes) }} / {{ formatBytes(status.memory.total_bytes) }}
              <template v-if="status.memory.swap_total_bytes > 0">
                · Swap {{ status.memory.swap_usage_percent.toFixed(0) }}%
              </template>
            </template>
          </p>
        </div>

        <div class="card kpi">
          <div class="kpi__head">
            <span class="kpi__label">系统负载 / 运行时长</span>
            <strong class="kpi__value">{{ status.load_avg.one.toFixed(2) }}</strong>
          </div>
          <p class="kpi__sub">
            1 / 5 / 15 分钟：{{ status.load_avg.one.toFixed(2) }} /
            {{ status.load_avg.five.toFixed(2) }} / {{ status.load_avg.fifteen.toFixed(2) }}
          </p>
          <p class="kpi__sub">已运行 {{ formatUptime(status.host.uptime_seconds) }} · {{ status.host.process_count }} 进程</p>
        </div>

        <div class="card kpi">
          <div class="kpi__head">
            <span class="kpi__label">网络实时吞吐</span>
            <strong class="kpi__value net-rate">↓ {{ formatRate(status.network_total.rx_bytes_per_sec) }}</strong>
          </div>
          <p class="kpi__sub">↑ 上行 {{ formatRate(status.network_total.tx_bytes_per_sec) }}</p>
          <p class="kpi__sub">
            累计 ↓ {{ formatBytes(status.network_total.received_bytes) }} /
            ↑ {{ formatBytes(status.network_total.transmitted_bytes) }}
          </p>
        </div>
      </section>

      <!-- 资源趋势图（实时 / 近 24 小时） -->
      <section class="card panel-block">
        <div class="panel-block__head">
          <div class="trend-head-left">
            <h2 class="panel-block__title">
              {{
                trendMode === '24h'
                  ? `近 24 小时趋势（${history24h.length} 个分钟点）`
                  : `实时趋势（最近 ${live.length} 次采样）`
              }}
            </h2>
            <div class="trend-tabs">
              <button
                type="button"
                class="button button--sm"
                :class="{ 'button--primary': trendMode === 'live' }"
                @click="trendMode = 'live'"
              >
                实时 (5s)
              </button>
              <button
                type="button"
                class="button button--sm"
                :class="{ 'button--primary': trendMode === '24h' }"
                :disabled="loading24h"
                @click="trendMode = '24h'"
              >
                {{ loading24h ? '加载中…' : '近 24 小时' }}
              </button>
            </div>
          </div>
          <span v-if="rootDisk" class="muted">
            根分区 {{ rootDisk.mount_point }}：{{ rootDisk.usage_percent.toFixed(1) }}%（{{ formatBytes(rootDisk.available_bytes) }} 可用）
          </span>
        </div>
        <div class="trend-settings">
          <div class="trend-tabs" role="group" aria-label="趋势指标">
            <button v-for="item in seriesGroups" :key="item" type="button" class="button button--sm"
              :class="{ 'button--primary': group === item }" :aria-pressed="group === item" @click="group = item">{{ item }}</button>
          </div>
          <span v-if="group === '数据库'" class="muted">
            选中时段新增 {{ recentSlow }} 次慢查询 · 全局阈值 {{ status.database.slow_query_threshold_seconds ?? '—' }} 秒
          </span>
        </div>
        <div ref="chartEl" class="trend-chart" :aria-label="group + '趋势图'" />
      </section>

      <!-- 主机信息 + 服务状态 -->
      <div class="two-col">
        <section class="card panel-block">
          <h2 class="panel-block__title">主机与运行时环境</h2>
          <dl class="kv-grid">
            <dt>主机名</dt><dd>{{ status.host.hostname || '—' }}</dd>
            <dt>操作系统</dt><dd>{{ status.host.os_name }} {{ status.host.os_version }}</dd>
            <dt>内核 / 架构</dt><dd>{{ status.host.kernel_version || '—' }} · {{ status.host.arch }}</dd>
            <dt>CPU 型号</dt><dd>{{ status.cpu.brand || '—' }}</dd>
            <dt>应用版本</dt><dd>{{ status.app.name }} v{{ status.app.version }}（{{ status.app.env }}）</dd>
            <dt>运行时 / RSS</dt>
            <dd>
              {{ status.app.runtime }}
              <template v-if="status.app.process_rss_bytes"> · {{ formatBytes(status.app.process_rss_bytes) }}</template>
            </dd>
            <dt>Rust 加速层</dt>
            <dd>qingci_accel v{{ status.app.accel.version || '—' }}</dd>
          </dl>
        </section>

        <section class="card panel-block">
          <div class="panel-block__head">
            <h2 class="panel-block__title">核心服务健康</h2>
            <RouterLink class="block__more" :to="areaPath('admin', '/certs')">管理证书 →</RouterLink>
          </div>
          <div class="service-list">
            <div class="service-item">
              <div>
                <strong>
                  MySQL 数据库
                  <small v-if="status.database.mysql_version" class="muted">v{{ status.database.mysql_version }}</small>
                </strong>
                <p class="muted">
                  <template v-if="status.database.table_count != null">
                    {{ status.database.table_count }} 张表 · 约 {{ status.database.total_rows }} 行
                    · 数据 {{ formatBytes(status.database.data_bytes || 0) }}
                    · 索引 {{ formatBytes(status.database.index_bytes || 0) }}
                  </template>
                  <template v-else>{{ status.database.detail || '等待检测' }}</template>
                </p>
                <p v-if="status.database.max_connections" class="muted">
                  连接 {{ status.database.threads_connected ?? 0 }}/{{ status.database.max_connections }}
                  ({{ status.database.connection_usage_percent?.toFixed(1) ?? 0 }}%)
                  <template v-if="status.database.buffer_pool_hit_rate != null">
                    · 缓冲池命中 {{ status.database.buffer_pool_hit_rate.toFixed(2) }}%
                  </template>
                  · 实例累计慢查询 {{ status.database.slow_queries ?? 0 }}
                  <template v-if="status.database.uptime_seconds">
                    · 运行 {{ formatUptime(status.database.uptime_seconds) }}
                  </template>
                </p>
              </div>
              <span class="pill" :class="status.database.status === 'up' ? 'pill--ok' : 'pill--danger'">
                {{ status.database.status === 'up' ? `正常 (${status.database.latency_ms ?? 0} ms)` : '异常' }}
              </span>
            </div>

            <div class="service-item">
              <div>
                <strong>Rust 统一网关（:8001）</strong>
                <p class="muted">承载公开只读 API 与 WebSSH 终端</p>
              </div>
              <span class="pill" :class="status.gateway.status === 'up' ? 'pill--ok' : 'pill--muted'">
                {{ status.gateway.status === 'up' ? `在线 (${status.gateway.latency_ms ?? 0} ms)` : '未连接' }}
              </span>
            </div>

            <div class="service-item">
              <div>
                <strong>SSL 域名证书</strong>
                <p class="muted">
                  部署目录 <code>{{ status.ssl.cert_dir }}</code>
                  · 重载钩子：{{ status.ssl.reload_hook_configured ? '已配置' : '未配置' }}
                </p>
              </div>
              <span
                class="pill"
                :class="
                  status.ssl.expired > 0 || status.ssl.failed > 0
                    ? 'pill--danger'
                    : status.ssl.expiring_soon > 0
                      ? 'pill--warn'
                      : 'pill--ok'
                "
              >
                {{ status.ssl.active }}/{{ status.ssl.total }} 有效
              </span>
            </div>
          </div>
        </section>
      </div>

      <!-- 每核 CPU -->
      <details v-if="status.cpu.per_core_percent.length" class="card panel-block">
        <summary class="panel-block__title">CPU 核心负载（{{ status.cpu.per_core_percent.length }} 逻辑核）</summary>
        <div class="cores-grid">
          <div v-for="(val, idx) in status.cpu.per_core_percent" :key="idx" class="core-item">
            <div class="core-item__head">
              <span>CPU {{ idx }}</span>
              <strong :class="usageClass(val)">{{ val.toFixed(1) }}%</strong>
            </div>
            <div class="meter meter--sm">
              <div class="meter__bar" :class="usageClass(val)" :style="{ width: `${Math.min(100, val)}%` }" />
            </div>
          </div>
        </div>
      </details>

      <!-- 磁盘分区表 -->
      <section class="card panel-block">
        <h2 id="disk-table-title" class="panel-block__title">磁盘与挂载点</h2>
        <div class="table-wrapper" tabindex="0" role="region" aria-labelledby="disk-table-title">
          <table class="data-table">
            <thead>
              <tr>
                <th>挂载点</th>
                <th>设备</th>
                <th>文件系统</th>
                <th>已用 / 总量</th>
                <th>可用</th>
                <th>使用率</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="d in status.disks" :key="d.mount_point">
                <th><code>{{ d.mount_point }}</code></th>
                <td class="muted">{{ d.name || '—' }}</td>
                <td class="muted">{{ d.fs_type || '—' }}</td>
                <td>{{ formatBytes(d.used_bytes) }} / {{ formatBytes(d.total_bytes) }}</td>
                <td>{{ formatBytes(d.available_bytes) }} <strong v-if="lowDisk(d)" style="color:var(--color-warn)">空间不足</strong></td>
                <td class="usage-cell">
                  <div class="meter meter--sm">
                    <div
                      class="meter__bar"
                      :class="usageClass(d.usage_percent, 80, 92)"
                      :style="{ width: `${Math.min(100, d.usage_percent)}%` }"
                    />
                  </div>
                  <span :class="usageClass(d.usage_percent, 80, 92)">{{ d.usage_percent.toFixed(1) }}%</span>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>

      <!-- 网卡与进程表 -->
      <div class="two-col">
        <section class="card panel-block">
          <h2 id="net-table-title" class="panel-block__title">网络接口</h2>
          <p v-if="!status.networks.length" class="muted">未检测到非回环网络接口。</p>
          <div v-else class="table-wrapper" tabindex="0" role="region" aria-labelledby="net-table-title">
            <table class="data-table">
              <thead>
                <tr>
                  <th>接口</th>
                  <th>实时下行 / 上行</th>
                  <th>累计接收 / 发送</th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="n in status.networks" :key="n.name">
                  <th><code>{{ n.name }}</code></th>
                  <td>↓ {{ formatRate(n.rx_bytes_per_sec) }} / ↑ {{ formatRate(n.tx_bytes_per_sec) }}</td>
                  <td class="muted">{{ formatBytes(n.received_bytes) }} / {{ formatBytes(n.transmitted_bytes) }}</td>
                </tr>
              </tbody>
            </table>
          </div>
        </section>

        <section class="card panel-block">
          <h2 id="proc-table-title" class="panel-block__title">高占用进程（Top 8）</h2>
          <div class="table-wrapper" tabindex="0" role="region" aria-labelledby="proc-table-title">
            <table class="data-table">
              <thead>
                <tr>
                  <th>PID</th>
                  <th>进程名</th>
                  <th>CPU</th>
                  <th>内存</th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="p in status.top_processes" :key="p.pid">
                  <td class="muted">{{ p.pid }}</td>
                  <th>{{ p.name }}</th>
                  <td>{{ p.cpu_percent.toFixed(1) }}%</td>
                  <td>{{ formatBytes(p.memory_bytes) }}</td>
                </tr>
              </tbody>
            </table>
          </div>
        </section>
      </div>
    </template>
  </ContentPage>
</template>

<style scoped>
summary.panel-block__title {display:list-item;cursor:pointer}
details:not([open]) summary.panel-block__title {margin:0}
summary.panel-block__title:hover {color:var(--color-accent)}
.kv-grid dd {overflow-wrap:anywhere}
.header-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.75rem;
}
.poll-toggle {
  display: inline-flex;
  align-items: center;
  gap: 0.45rem;
  font-size: var(--text-sm);
  color: var(--color-text-muted);
  cursor: pointer;
}
.meta-line {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.5rem;
  margin: -0.5rem 0 1.25rem;
  font-size: var(--text-xs);
}
.kpi-grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: var(--grid-gutter);
  margin-bottom: var(--space-5);
}
.kpi {
  padding: var(--space-4) var(--space-5);
  display: flex;
  flex-direction: column;
  gap: 0.55rem;
}
.kpi__head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 0.5rem;
}
.kpi__label {
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}
.kpi__value {
  font-size: 1.45rem;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}
.net-rate {
  font-size: 1.15rem;
}
.kpi__sub {
  margin: 0;
  font-size: var(--text-xs);
  color: var(--color-text-muted);
  font-variant-numeric: tabular-nums;
}
.meter {
  height: 0.5rem;
  border-radius: var(--radius-pill);
  background: var(--color-input);
  border: 1px solid var(--color-border-soft);
  overflow: hidden;
}
.meter--sm {
  height: 0.35rem;
}
.meter__bar {
  height: 100%;
  border-radius: var(--radius-pill);
  background: var(--color-ok);
  transition: width 0.3s ease;
}
.meter__bar.is-warn { background: var(--color-warn); }
.meter__bar.is-danger { background: var(--color-danger); }
.is-ok { color: var(--color-ok); }
.is-warn { color: var(--color-warn); }
.is-danger { color: var(--color-danger); }

.panel-block {
  min-width: 0; overflow-wrap: anywhere;
  padding: var(--space-5);
  margin-bottom: var(--space-5);
}
.trend-head-left {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.65rem;
}
.trend-settings { display:flex; align-items:center; flex-wrap:wrap; gap:.85rem; margin-bottom:1rem; font-size:var(--text-xs) }
.trend-tabs {
  display: inline-flex;
  gap: 0.35rem;
}
.panel-block__head {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  justify-content: space-between;
  gap: 0.75rem;
  margin-bottom: 0.85rem;
}
.panel-block__title {
  margin: 0 0 0.85rem;
  font-size: var(--text-base);
  font-weight: 600;
}
.panel-block__head .panel-block__title {
  margin-bottom: 0;
}
.block__more {
  font-size: var(--text-xs);
  color: var(--color-accent);
}
.trend-chart {
  width: 100%;
  height: 260px;
}
.two-col {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--grid-gutter);
}
.kv-grid {
  display: grid;
  grid-template-columns: 6.5rem minmax(0, 1fr);
  gap: 0.6rem 0.75rem;
  margin: 0;
  font-size: var(--text-sm);
}
.kv-grid dt {
  color: var(--color-text-dim);
}
.kv-grid dd {
  margin: 0;
  word-break: break-word;
}
.service-list {
  display: flex;
  flex-direction: column;
  gap: 0.8rem;
}
.service-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  padding: .75rem 0;
}
.service-item + .service-item {
  border-top:1px solid var(--color-border-soft);
}
.service-item > div { min-width:0; overflow-wrap:anywhere; }
.service-item code { white-space:normal; }
@media(max-width:38rem) {
  .service-item { flex-direction:column; align-items:flex-start; }
}
.service-item p {
  margin: 0.2rem 0 0;
  font-size: var(--text-xs);
}
.pill {
  display: inline-flex;
  align-items: center;
  padding: 0.18rem 0.55rem;
  border-radius: var(--radius-pill);
  font-size: 0.72rem;
  font-weight: 500;
  white-space: nowrap;
}
.pill--ok { background: var(--color-ok-bg); color: var(--color-ok); border: 1px solid var(--color-ok-soft); }
.pill--warn { background: var(--color-warn-bg); color: var(--color-warn); border: 1px solid var(--color-warn-soft); }
.pill--danger { background: var(--color-danger-bg); color: var(--color-danger); border: 1px solid var(--color-danger-soft); }
.pill--info { background: var(--color-accent-soft); color: var(--color-accent); border: 1px solid var(--color-accent-border); }
.pill--muted { background: var(--color-surface-soft); color: var(--color-text-muted); border: 1px solid var(--color-border); }

.cores-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(120px, 1fr));
  gap: 0.7rem;
}
.core-item {
  padding: 0.55rem 0.7rem;
  border-radius: var(--radius-sm);
  background: var(--color-input);
  border: 1px solid var(--color-border-soft);
}
.core-item__head {
  display: flex;
  justify-content: space-between;
  font-size: 0.75rem;
  margin-bottom: 0.35rem;
  font-variant-numeric: tabular-nums;
}

.table-wrapper {
  overflow: auto;
  max-inline-size: 100%;
  container-type: inline-size;
}
.data-table {
  width: 100%;
  border-collapse: separate;
  border-spacing: 0;
  font-size: var(--text-sm);
}
.data-table thead th {
  position: sticky;
  inset-block-start: 0;
  z-index: 1;
  background: var(--color-surface);
  text-align: left;
  padding: 0.55rem 0.7rem;
  font-size: var(--text-xs);
  color: var(--color-text-dim);
  border-bottom: 1px solid var(--color-border);
  white-space: nowrap;
}
.data-table tbody th,
.data-table tbody td {
  padding: 0.6rem 0.7rem;
  text-align: left;
  border-bottom: 1px solid var(--color-border-soft);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.usage-cell {
  display: flex;
  align-items: center;
  gap: 0.6rem;
  min-width: 140px;
}
.usage-cell .meter {
  flex: 1;
}

@media (max-width: 72rem) {
  .kpi-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .two-col { grid-template-columns: minmax(0, 1fr); }
}
@media (max-width: 40rem) {
  .kpi-grid { grid-template-columns: minmax(0, 1fr); }
}
</style>
