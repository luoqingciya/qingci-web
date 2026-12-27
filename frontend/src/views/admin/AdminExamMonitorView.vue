<script setup lang="ts">
/**
 * 实时监控面板（规划书 11.5）。
 *
 * 每 10 秒轮询一次 `/exams/{id}/monitor`，展示在线状态、答题进度、切屏次数与最近抓拍。
 * 后端已按「异常多 → 少」排序，前端不再重排，避免两处排序规则漂移。
 *
 * 三个刻意的取舍：
 *
 * - **页面不可见时暂停轮询**：监考老师切走标签页时继续拉取纯属浪费，回来立刻补拉一次。
 * - **抓拍缩略图走鉴权接口**：`/uploads/proctor/**` 被后端拦掉，只能带 Cookie 请求
 *   `/api/v1/exam/proctor/snapshots/{id}/file`，因此直接用 `<img src>`（同源自动带 Cookie）。
 * - **不做自动刷新动画**：每次轮询直接替换数据，避免行高跳动导致看错人。
 */
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useRoute } from 'vue-router'

import {
  fetchExam,
  fetchMonitorOverview,
  fetchSubmissionSnapshots,
  resetSubmissionSession,
  snapshotFileUrl,
} from '../../api/exam'
import type { Exam, MonitorOverview, MonitorRow, SubmissionSnapshot } from '../../api/types'
import { SCREEN_SHARE_LABELS } from '../../api/types'
import ContentPage from '../../components/ContentPage.vue'
import PageState from '../../components/PageState.vue'
import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
import { useToast } from '../../composables/useToast'
import { formatDateTime } from '../../utils/format'
import { areaPath } from '../../utils/nav'

const POLL_INTERVAL_MS = 10_000

const route = useRoute()
const dialog = useDialog()
const toast = useToast()
const examId = computed(() => Number(route.params.id))

const exam = ref<Exam | null>(null)
const overview = ref<MonitorOverview | null>(null)
const loading = ref(true)
const refreshing = ref(false)
const paused = ref(false)
const error = ref<string | null>(null)
const updatedAt = ref<string | null>(null)
const expanded = ref<number | null>(null)
const snapshots = ref<SubmissionSnapshot[]>([])
const snapshotLoading = ref(false)

let pollTimer: number | undefined
let inFlightLoad = false
let snapshotReqId = 0

const summary = computed(() => overview.value?.summary ?? null)
const rows = computed<MonitorRow[]>(() => overview.value?.rows ?? [])

const summaryCards = computed(() => {
  const data = summary.value
  if (!data) return []
  return [
    { label: '应考', value: data.participant_count },
    { label: '已开始', value: data.submission_count },
    { label: '进行中', value: data.in_progress_count },
    { label: '已交卷', value: data.submitted_count },
    { label: '在线', value: data.online_count, tone: 'ok' },
    { label: '离线', value: data.offline_count, tone: data.offline_count ? 'warn' : '' },
    { label: '异常', value: data.anomaly_total, tone: data.anomaly_total ? 'danger' : '' },
    { label: '抓拍', value: data.snapshot_total },
  ]
})

function screenShareLabel(row: MonitorRow): string {
  return row.screen_share_state ? SCREEN_SHARE_LABELS[row.screen_share_state] : '未上报'
}

function progressLabel(row: MonitorRow): string {
  const current = row.current_question_no
  return current ? `第 ${current} 题` : '—'
}

const anomaliesOnly = ref(false)
const offlineOnly = ref(false)
const visibleRows = computed(() => rows.value.filter(row =>
  (!anomaliesOnly.value || row.anomaly_count > 0) &&
  (!offlineOnly.value || (row.status === 0 && !row.online))))
const failures = ref(0)
let retryAt = 0

async function load(showSpinner = false): Promise<void> {
  if (inFlightLoad) return
  inFlightLoad = true
  if (showSpinner && !overview.value) loading.value = true
  else refreshing.value = true
  error.value = null
  const prevShotCount =
    expanded.value !== null
      ? rows.value.find((r) => r.submission_id === expanded.value)?.snapshot_count ?? 0
      : 0

  try {
    overview.value = await fetchMonitorOverview(examId.value)
    updatedAt.value = new Date().toISOString()
    if (!exam.value) exam.value = await fetchExam(examId.value)
    failures.value = 0
    retryAt = 0

    // 轮询时若展开的考生抓拍数量增加，静默同步抓拍列表
    if (expanded.value !== null) {
      const currentRow = overview.value.rows.find((r) => r.submission_id === expanded.value)
      if (currentRow && currentRow.snapshot_count > prevShotCount) {
        const activeId = expanded.value
        const reqId = ++snapshotReqId
        void fetchSubmissionSnapshots(activeId)
          .then((data) => {
            if (reqId === snapshotReqId && expanded.value === activeId) {
              snapshots.value = data.items
            }
          })
          .catch(() => {})
      }
    }
  } catch (err) {
    const msg = err instanceof Error ? err.message : '加载失败'
    failures.value++
    retryAt = Date.now() + Math.min(60000, POLL_INTERVAL_MS * 2 ** failures.value)
    if (!overview.value) error.value = msg
    else if (failures.value === 1) toast.error(msg)
  } finally {
    loading.value = false
    refreshing.value = false
    inFlightLoad = false
  }
}

function startPolling(): void {
  stopPolling()
  pollTimer = window.setInterval(() => {
    // 标签页不可见或已暂停时跳过
    if (Date.now() >= retryAt && !paused.value && document.visibilityState === 'visible') void load()
  }, POLL_INTERVAL_MS)
}

function stopPolling(): void {
  if (pollTimer !== undefined) {
    window.clearInterval(pollTimer)
    pollTimer = undefined
  }
}

function togglePause(): void {
  paused.value = !paused.value
  if (!paused.value) void load()
}

function onVisibilityChange(): void {
  // 回到页面立刻补拉一次，不让老师盯着 10 秒前的旧数据
  if (!paused.value && document.visibilityState === 'visible') void load()
}

async function toggleRow(row: MonitorRow): Promise<void> {
  if (expanded.value === row.submission_id) {
    snapshotReqId += 1
    expanded.value = null
    snapshots.value = []
    snapshotLoading.value = false
    return
  }
  const targetId = row.submission_id
  const reqId = ++snapshotReqId
  expanded.value = targetId
  snapshots.value = []
  snapshotLoading.value = true
  try {
    const data = await fetchSubmissionSnapshots(targetId)
    if (reqId !== snapshotReqId || expanded.value !== targetId) return
    snapshots.value = data.items
  } catch (err) {
    if (reqId !== snapshotReqId || expanded.value !== targetId) return
    toast.error(err instanceof Error ? err.message : '抓拍加载失败')
  } finally {
    if (reqId === snapshotReqId) snapshotLoading.value = false
  }
}

function openSnapshot(id: number): void {
  // 走鉴权接口，新窗口同样带 Cookie
  window.open(snapshotFileUrl(id), '_blank', 'noopener')
}

const resettingId = ref<number | null>(null)

async function onResetSession(row: MonitorRow): Promise<void> {
  const confirmed = await dialog.confirm({
    title: `重置 ${row.name}（${row.student_no}）的设备会话？`,
    message: '重置后当前设备将失效，考生可在新设备上重新输入姓名与学号续答，已保存作答保留。',
    confirmText: '确认重置',
    tone: 'warn',
  })
  if (!confirmed) return
  resettingId.value = row.submission_id
  try {
    await resetSubmissionSession(row.submission_id)
    toast.success(`已重置 ${row.name} 的设备会话，可换机续答`)
    await load()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '重置失败')
  } finally {
    resettingId.value = null
  }
}

onMounted(() => {
  setPageMeta({ title: '实时监控' })
  void load(true)
  startPolling()
  document.addEventListener('visibilitychange', onVisibilityChange)
})

onUnmounted(() => {
  stopPolling()
  document.removeEventListener('visibilitychange', onVisibilityChange)
})
</script>

<template>
  <ContentPage area="admin">

    <div class="head">
      <div>
        <h1 class="title">实时监控{{ exam ? ` · ${exam.title}` : '' }}</h1>
        <p class="sub">
          <template v-if="updatedAt">更新于 {{ formatDateTime(updatedAt) }} {{ paused || failures ? '' : '· 每 10 秒自动刷新' }}</template>
          <template v-else>每 10 秒自动刷新</template>
        </p>
      </div>
      <div class="head__actions">
        <button class="button button--sm" type="button" @click="togglePause">
          {{ paused ? '恢复自动刷新' : '暂停自动刷新' }}
        </button>
        <button class="button button--sm" type="button" :disabled="refreshing" @click="load()">
          {{ refreshing ? '刷新中…' : '立即刷新' }}
        </button>
        <RouterLink class="button button--sm" :to="areaPath('admin', `/exams/${examId}`)">
          返回考试
        </RouterLink>
      </div>
    </div>

    <PageState v-if="loading && !overview" kind="loading" title="正在加载实时监控" />
    <PageState
      v-else-if="error && !overview"
      kind="error"
      title="监控数据加载失败"
      :description="error"
      action-label="重试"
      @action="load(true)"
    />

    <template v-else-if="overview">
      <p v-if="error" class="hint hint--error">{{ error }}</p>
      <ul class="cards">
        <li
          v-for="card in summaryCards"
          :key="card.label"
          class="card"
          :class="card.tone ? `card--${card.tone}` : ''"
        >
          <span class="card__value">{{ card.value }}</span>
          <span class="card__label">{{ card.label }}</span>
        </li>
      </ul>

      <p v-if="failures" role="alert">刷新失败，当前显示上次的数据。{{ paused ? '已暂停自动刷新。' : '已降低自动刷新频率，可立即重试。' }}</p>
      <div v-if="rows.length" class="monitor-filters">
        <label><input type="checkbox" v-model="anomaliesOnly" /> 仅看异常</label>
        <label><input type="checkbox" v-model="offlineOnly" /> 仅看离线未交卷</label>
        <span>{{ visibleRows.length }} / {{ rows.length }} 人</span>
      </div>
      <PageState v-if="rows.length && !visibleRows.length" kind="empty" title="没有符合筛选条件的考生" />
      <PageState
        v-else-if="!rows.length"
        kind="empty"
        title="还没有考生开始作答"
        description="考生进入考试后会实时出现在这里。"
      />

      <div v-else class="table-wrap exam-table">
      <table class="table">
        <thead>
          <tr>
            <th>学号</th>
            <th>姓名</th>
            <th>状态</th>
            <th>进度</th>
            <th>当前题</th>
            <th>切屏</th>
            <th>失焦</th>
            <th>异常</th>
            <th>抓拍</th>
            <th>屏幕共享</th>
            <th>最近心跳</th>
            <th>操作</th>
          </tr>
        </thead>
        <tbody>
          <template v-for="row in visibleRows" :key="row.submission_id">
            <tr class="monitor-row" :class="{ 'is-anomaly': row.anomaly_count > 0, 'is-open': expanded === row.submission_id }">
              <td class="mono student-no">{{ row.student_no }}</td>
              <td class="student-name">{{ row.name }}</td>
              <td class="student-status">
                <span
                  class="badge"
                  :class="row.status !== 0 ? '' : row.online ? 'badge--online' : 'badge--offline'"
                >
                  {{ row.status === 0 ? (row.online ? '在线' : '离线') : row.status_label }}
                </span>
              </td>
              <td class="mono half" data-label="进度">{{ row.answered_count }} / {{ row.question_count }}</td>
              <td class="mono half" data-label="当前题">{{ progressLabel(row) }}</td>
              <td class="mono" data-label="切屏" :class="{ 'cell--warn': row.tab_hidden_count > 0 }">
                {{ row.tab_hidden_count }}
              </td>
              <td class="mono" data-label="失焦" :class="{ 'cell--warn': row.window_blur_count > 0 }">
                {{ row.window_blur_count }}
              </td>
              <td class="mono" data-label="异常" :class="{ 'cell--danger': row.anomaly_count > 0 }">
                {{ row.anomaly_count }}
              </td>
              <td class="mono" data-label="抓拍">{{ row.snapshot_count }}</td>
              <td class="full" data-label="屏幕共享">{{ screenShareLabel(row) }}</td>
              <td class="mono cell--muted full" data-label="最近心跳">{{ formatDateTime(row.last_heartbeat_at) || '—' }}</td>
              <td class="row-actions">
                <button
                  v-if="row.status === 0"
                  class="link"
                  type="button"
                  :disabled="resettingId === row.submission_id"
                  @click="onResetSession(row)"
                >
                  {{ resettingId === row.submission_id ? '重置中…' : '重置会话' }}
                </button>
                <button class="link" type="button" :aria-expanded="expanded === row.submission_id" @click="toggleRow(row)">
                  {{ expanded === row.submission_id ? '收起' : '详情' }}
                </button>
              </td>
            </tr>

            <tr v-if="expanded === row.submission_id" class="detail-row">
              <td class="detail" colspan="12">
                <div class="detail__grid">
                  <div class="detail__block">
                    <p class="detail__title">环境信息</p>
                    <template v-if="row.client">
                      <p class="detail__row"><span>IP</span>{{ row.client.ip || '—' }}</p>
                      <p class="detail__row">
                        <span>系统</span>{{ [row.client.os_name, row.client.os_version].filter(Boolean).join(' ') || '—' }}
                      </p>
                      <p class="detail__row">
                        <span>浏览器</span>{{ [row.client.browser_name, row.client.browser_version].filter(Boolean).join(' ') || '—' }}
                      </p>
                      <p class="detail__row"><span>设备</span>{{ row.client.device_type || '—' }}</p>
                      <p class="detail__row"><span>屏幕</span>{{ row.client.screen || '—' }} @{{ row.client.pixel_ratio ?? '—' }}x</p>
                      <p class="detail__row"><span>时区</span>{{ row.client.timezone || '—' }}</p>
                      <p class="detail__row"><span>语言</span>{{ row.client.language || '—' }}</p>
                      <p class="detail__row"><span>指纹</span>{{ row.client.fingerprint || '—' }}</p>
                      <p class="detail__row detail__row--ua"><span>UA</span>{{ row.client.user_agent || '—' }}</p>
                    </template>
                    <p v-else class="detail__empty">考生尚未上报环境信息。</p>
                  </div>

                  <div class="detail__block">
                    <p class="detail__title">抓拍（{{ snapshots.length }}）</p>
                    <p v-if="snapshotLoading" class="detail__empty">加载中…</p>
                    <p v-else-if="!snapshots.length" class="detail__empty">暂无抓拍。</p>
                    <ul v-else class="shots">
                      <li v-for="shot in snapshots" :key="shot.id">
                        <button class="shot" type="button" @click="openSnapshot(shot.id)">
                          <img :src="snapshotFileUrl(shot.id)" :alt="`抓拍 ${shot.id}`" loading="lazy" />
                          <span class="shot__time">{{ formatDateTime(shot.captured_at) }}</span>
                        </button>
                      </li>
                    </ul>
                  </div>
                </div>
              </td>
            </tr>
          </template>
        </tbody>
      </table>
      </div>
    </template>
  </ContentPage>
</template>

<style scoped src="./examTable.css"></style>
<style scoped>
.monitor-filters { display: flex; gap: 1rem; flex-wrap: wrap; margin-block: 1rem; font-size: .875rem; }

.sub {
  margin: 0;
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.head__actions {
  display: flex;
  gap: 0.6rem;
}

.row-actions {
  display: flex;
  gap: 0.6rem;
  white-space: nowrap;
}

.cards {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: var(--grid-gutter);
  margin: 0 0 var(--space-5);
  padding: 0;
  list-style: none;
}

.card {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
  padding: var(--space-3) var(--space-4);
}

.card__value {
  font-size: 1.25rem;
  font-variant-numeric: tabular-nums;
}

.card__label {
  font-size: 0.6875rem;
  color: var(--color-text-muted);
}

.card--ok .card__value {
  color: var(--color-ok);
}

.card--warn .card__value {
  color: var(--color-warn);
}

.card--danger .card__value {
  color: var(--color-danger);
}

.table tr.is-anomaly {
  /* 用 14% 的低透明度底纹，不是 42%：同一条规则里文字是 --color-danger，
     底色一浓，红底红字的对比度只剩 ~2.5:1，远低于 WCAG AA 的 4.5:1。 */
  background: var(--color-danger-bg);
}

.table tr.is-open {
  background: var(--color-accent-soft);
}

.cell--muted {
  color: var(--color-text-muted);
  font-size: 0.6875rem;
}

.cell--warn {
  color: var(--color-warn);
}

.cell--danger {
  color: var(--color-danger);
  font-weight: 600;
}

.badge {
  padding: 0.05rem 0.45rem;
  font-size: 0.6875rem;
}

.badge--online {
  border-color: var(--color-ok-soft);
  color: var(--color-ok);
}

.badge--offline {
  border-color: var(--color-danger-soft);
  color: var(--color-danger);
}

.detail {
  padding: 0.9rem 0.75rem 1.1rem !important;
}

.detail__grid {
  display: grid;
  grid-template-columns: minmax(14rem, 1fr) minmax(14rem, 2fr);
  gap: 1.25rem;
}

@media (min-width: 76rem) {
  .cards {
    grid-template-columns: repeat(8, minmax(0, 1fr));
    gap: .75rem;
  }
}

@media (max-width: 22rem) {
  .head__actions { gap: .35rem; }
  .head__actions .button { padding-inline: .4rem; }
  .monitor-filters { gap: .5rem; }
}

@container exam-table (max-width: 52rem) {
  .table .monitor-row { grid-template-columns: repeat(4, minmax(0, 1fr)); }
  .student-no, .half { grid-column: span 2; }
  .student-name { font-weight: 600; }
  .student-status { justify-self: end; }
  .table .detail-row { display: block; padding: 0; }
  .table .row-actions {
    display: flex;
    grid-column: 1 / -1;
    justify-content: flex-end;
    border-top: 1px solid var(--color-border);
    padding-top: .5rem;
  }

  .row-actions .link {
    padding-inline: .85rem;
    min-height: 2.75rem;
    border-radius: var(--radius-sm);
  }

  .row-actions .link[aria-expanded] { background: var(--color-accent-soft); }

  .detail__grid {
    grid-template-columns: minmax(0, 1fr);
  }
}

.detail__title {
  margin: 0 0 0.5rem;
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.detail__row {
  display: flex;
  gap: 0.5rem;
  margin: 0 0 0.25rem;
  font-size: 0.75rem;
  word-break: break-word;
}

.detail__row span {
  flex: 0 0 3.5rem;
  color: var(--color-text-muted);
}

.detail__row--ua {
  font-size: 0.6875rem;
  color: var(--color-text-muted);
}

.detail__empty {
  margin: 0;
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.shots {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
  margin: 0;
  padding: 0;
  list-style: none;
}

.shot {
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
  padding: 0;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: transparent;
  cursor: pointer;
  overflow: hidden;
}

.shot img {
  width: 10rem;
  height: 5.625rem;
  object-fit: cover;
  background: #000;
}

.shot__time {
  padding: 0.15rem 0.35rem;
  font-size: 0.625rem;
  color: var(--color-text-muted);
}

</style>
