<script setup lang="ts">
import { lowDisk } from '../../utils/serverAlerts'
/**
 * 后台服务器状态监控页（底层系统指标由 Rust `qingci_accel` / `sysinfo` 实时采集）。
 */
import { LineChart } from 'echarts/charts'
import { GridComponent, LegendComponent, TooltipComponent } from 'echarts/components'
import * as echarts from 'echarts/core'
import { CanvasRenderer } from 'echarts/renderers'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'

import {
  fetchServerHistory,
  fetchServerStatus,
  type ServerHistoryPoint,
  type ServerStatus,
} from '../../api/system'
import AdminNav from '../../components/AdminNav.vue'
import ContentPage from '../../components/ContentPage.vue'
import PageHeader from '../../components/PageHeader.vue'
import PageState from '../../components/PageState.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { formatDateTime } from '../../utils/format'
import { areaPath } from '../../utils/nav'

echarts.use([LineChart, GridComponent, LegendComponent, TooltipComponent, CanvasRenderer])

const MAX_SAMPLES = 30
const POLL_INTERVAL_MS = 5000

const loading = ref(true)
const refreshing = ref(false)
const error = ref<string | null>(null)
const status = ref<ServerStatus | null>(null)
const autoRefresh = ref(true)

const chartEl = ref<HTMLElement | null>(null)
let chart: echarts.ECharts | null = null
let pollTimer: number | null = null

const historyLabels = ref<string[]>([])
const historyLoad = ref<number[]>([])
const historyCpu = ref<number[]>([])
const historyMem = ref<number[]>([])
const historyRxKb = ref<number[]>([])
const historyTxKb = ref<number[]>([])

const trendMode = ref<'live' | '24h'>('live')
const history24h = ref<ServerHistoryPoint[]>([])
const loading24h = ref(false)

async function load24hHistory(): Promise<void> {
  loading24h.value = true
  try {
    const res = await fetchServerHistory(1440)
    history24h.value = res.points
    await nextTick()
    renderChart()
  } catch {
    // 忽略历史读取失败，保留实时数据
  } finally {
    loading24h.value = false
  }
}

watch(trendMode, (mode) => {
  if (mode === '24h') {
    void load24hHistory()
  } else {
    void nextTick().then(() => renderChart())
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
  const dt = new Date(s.collected_at)
  const label = Number.isNaN(dt.getTime())
    ? '--:--:--'
    : dt.toLocaleTimeString('zh-CN', { hour12: false, hour: '2-digit', minute: '2-digit', second: '2-digit' })

  historyLabels.value.push(label)
  historyLoad.value.push(s.load_avg.one)
  historyCpu.value.push(Number(s.cpu.usage_percent.toFixed(2)))
  historyMem.value.push(Number(s.memory.usage_percent.toFixed(2)))
  historyRxKb.value.push(Number((s.network_total.rx_bytes_per_sec / 1024).toFixed(2)))
  historyTxKb.value.push(Number((s.network_total.tx_bytes_per_sec / 1024).toFixed(2)))

  if (historyLabels.value.length > MAX_SAMPLES) {
    historyLabels.value.shift()
    historyLoad.value.shift()
    historyCpu.value.shift()
    historyMem.value.shift()
    historyRxKb.value.shift()
    historyTxKb.value.shift()
  }
}

function renderChart(): void {
  if (!chartEl.value) return
  if (!chart) {
    chart = echarts.init(chartEl.value)
  }
  const is24h = trendMode.value === '24h'
  const labels = is24h
    ? history24h.value.map((p) => {
        const d = new Date(p.timestamp)
        return Number.isNaN(d.getTime())
          ? p.timestamp
          : d.toLocaleTimeString('zh-CN', { hour12: false, hour: '2-digit', minute: '2-digit' })
      })
    : historyLabels.value
  const cpuSeries = is24h ? history24h.value.map((p) => p.cpu_percent) : historyCpu.value
  const memSeries = is24h ? history24h.value.map((p) => p.memory_percent) : historyMem.value
  const rxSeries = is24h
    ? history24h.value.map((p) => Number((p.rx_bytes_per_sec / 1024).toFixed(2)))
    : historyRxKb.value
  const txSeries = is24h
    ? history24h.value.map((p) => Number((p.tx_bytes_per_sec / 1024).toFixed(2)))
    : historyTxKb.value

  chart.setOption({
    backgroundColor: 'transparent',
    tooltip: {
      trigger: 'axis',
      backgroundColor: '#1b1e26',
      borderColor: 'rgba(215,218,230,0.2)',
      textStyle: { color: '#f5f2eb', fontSize: 12 },
    },
    legend: {
      top: 0,
      left: 'center',
      itemWidth: 14,
      itemGap: 12,
      textStyle: { color: '#b8b8c3', fontSize: 11 },
    },
    grid: { top: 58, left: 42, right: 48, bottom: 26 },
    xAxis: {
      type: 'category',
      boundaryGap: labels.length <= 1,
      data: labels,
      axisLine: { lineStyle: { color: 'rgba(215,218,230,0.18)' } },
      axisLabel: { color: '#a5a5b0', fontSize: 11 },
    },
    yAxis: [
      {
        type: 'value',
        min: 0,
        max: 100,
        name: '%',
        nameTextStyle: { color: '#a5a5b0', fontSize: 11 },
        axisLabel: { color: '#a5a5b0', fontSize: 11 },
        splitLine: { lineStyle: { color: 'rgba(215,218,230,0.08)' } },
      },
      {
        type: 'value',
        min: 0,
        name: 'KB/s',
        nameTextStyle: { color: '#a5a5b0', fontSize: 11 },
        axisLabel: { color: '#a5a5b0', fontSize: 11 },
        splitLine: { show: false },
      },
      { type:'value', min:0, show:false },
    ],
    series: [
      { name:'1 分钟负载', type:'line', yAxisIndex:2, showSymbol:false,
        lineStyle:{ width:1.6, type:'dashed' }, itemStyle:{ color:'#c89ff0' },
        data:is24h ? history24h.value.map(p => p.load_one) : historyLoad.value },
      {
        name: 'CPU %',
        type: 'line',
        smooth: true,
        symbol: 'circle',
        symbolSize: 6,
        showSymbol: labels.length <= 2,
        showAllSymbol: true,
        data: cpuSeries,
        lineStyle: { width: 2, color: '#e8cd95' },
        areaStyle: { color: 'rgba(232, 205, 149, 0.14)' },
      },
      {
        name: '内存 %',
        type: 'line',
        smooth: true,
        symbol: 'circle',
        symbolSize: 6,
        showSymbol: labels.length <= 2,
        showAllSymbol: true,
        data: memSeries,
        lineStyle: { width: 2, color: '#9ed3a6' },
        areaStyle: { color: 'rgba(158, 211, 166, 0.10)' },
      },
      {
        name: '下行 KB/s',
        type: 'line',
        yAxisIndex: 1,
        smooth: true,
        symbol: 'circle',
        symbolSize: 6,
        showSymbol: labels.length <= 2,
        showAllSymbol: true,
        data: rxSeries,
        lineStyle: { width: 1.5, type: 'dashed', color: '#7eb7e8' },
      },
      {
        name: '上行 KB/s',
        type: 'line',
        yAxisIndex: 1,
        smooth: true,
        symbol: 'circle',
        symbolSize: 6,
        showSymbol: labels.length <= 2,
        showAllSymbol: true,
        data: txSeries,
        lineStyle: { width: 1.5, type: 'dashed', color: '#dd7f86' },
      },
    ],
  })
}

function handleResize(): void {
  chart?.resize()
}

async function load(silent = false): Promise<void> {
  if (silent && status.value) {
    refreshing.value = true
  } else {
    loading.value = true
  }
  if (!silent) error.value = null
  try {
    const result = await fetchServerStatus()
    status.value = result
    error.value = null
    pushSample(result)
    await nextTick()
    renderChart()
  } catch (err) {
    const msg = err instanceof Error ? err.message : '加载服务器状态失败'
    if (!status.value) error.value = msg
  } finally {
    loading.value = false
    refreshing.value = false
  }
}

function startPolling(): void {
  stopPolling()
  if (!autoRefresh.value) return
  pollTimer = window.setInterval(() => {
    if (document.visibilityState === 'visible' && !refreshing.value) {
      void load(true)
    }
  }, POLL_INTERVAL_MS)
}

function stopPolling(): void {
  if (pollTimer !== null) {
    window.clearInterval(pollTimer)
    pollTimer = null
  }
}

watch(autoRefresh, () => {
  startPolling()
})

function onVisibilityChange(): void {
  if (document.visibilityState === 'visible' && autoRefresh.value) {
    void load(true)
  }
}

onMounted(() => {
  setPageMeta({ title: '服务器状态' })
  window.addEventListener('resize', handleResize)
  document.addEventListener('visibilitychange', onVisibilityChange)
  void load().then(() => startPolling())
})

onUnmounted(() => {
  stopPolling()
  window.removeEventListener('resize', handleResize)
  document.removeEventListener('visibilitychange', onVisibilityChange)
  chart?.dispose()
  chart = null
})
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <PageHeader title="服务器状态">
      <div class="header-actions">
        <label class="poll-toggle">
          <input v-model="autoRefresh" type="checkbox" />
          <span>每 5 秒自动刷新</span>
        </label>
        <button class="button button--sm" type="button" :disabled="refreshing" @click="load(true)">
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
                  ? `近 24 小时资源趋势（Rust 环形缓冲 · ${history24h.length} 个分钟点）`
                  : `实时资源趋势（最近 ${historyLabels.length} 次采样）`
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
        <div ref="chartEl" class="trend-chart" aria-label="CPU 内存、负载与网络趋势图" />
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
            <dt>Python / RSS</dt>
            <dd>
              Python {{ status.app.python_version }}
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
                  ({{ status.database.connection_usage_percent ?? 0 }}%)
                  <template v-if="status.database.buffer_pool_hit_rate != null">
                    · 缓冲池命中 {{ status.database.buffer_pool_hit_rate }}%
                  </template>
                  · 慢查询 {{ status.database.slow_queries ?? 0 }}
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
