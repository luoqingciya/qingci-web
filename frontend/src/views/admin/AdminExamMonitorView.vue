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
 *   `/api/exam/proctor/snapshots/{id}/file`，因此直接用 `<img src>`（同源自动带 Cookie）。
 * - **不做自动刷新动画**：每次轮询直接替换数据，避免行高跳动导致看错人。
 */
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useRoute } from 'vue-router'

import { fetchExam, fetchMonitorOverview, fetchSubmissionSnapshots, snapshotFileUrl } from '../../api/exam'
import type { Exam, MonitorOverview, MonitorRow, SubmissionSnapshot } from '../../api/types'
import { SCREEN_SHARE_LABELS } from '../../api/types'
import AdminNav from '../../components/AdminNav.vue'
import ContentPage from '../../components/ContentPage.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { formatDateTime } from '../../utils/format'
import { areaPath } from '../../utils/nav'

const POLL_INTERVAL_MS = 10_000

const route = useRoute()
const examId = computed(() => Number(route.params.id))

const exam = ref<Exam | null>(null)
const overview = ref<MonitorOverview | null>(null)
const loading = ref(true)
const error = ref<string | null>(null)
const updatedAt = ref<string | null>(null)
const expanded = ref<number | null>(null)
const snapshots = ref<SubmissionSnapshot[]>([])
const snapshotLoading = ref(false)

let pollTimer: number | undefined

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

async function load(showSpinner = false): Promise<void> {
  if (showSpinner) loading.value = true
  error.value = null
  try {
    overview.value = await fetchMonitorOverview(examId.value)
    updatedAt.value = new Date().toISOString()
    if (!exam.value) exam.value = await fetchExam(examId.value)
  } catch (err) {
    error.value = err instanceof Error ? err.message : '加载失败'
  } finally {
    loading.value = false
  }
}

function startPolling(): void {
  stopPolling()
  pollTimer = window.setInterval(() => {
    // 标签页不可见时跳过，省掉无意义的请求
    if (document.visibilityState === 'visible') void load()
  }, POLL_INTERVAL_MS)
}

function stopPolling(): void {
  if (pollTimer !== undefined) {
    window.clearInterval(pollTimer)
    pollTimer = undefined
  }
}

function onVisibilityChange(): void {
  // 回到页面立刻补拉一次，不让老师盯着 10 秒前的旧数据
  if (document.visibilityState === 'visible') void load()
}

async function toggleRow(row: MonitorRow): Promise<void> {
  if (expanded.value === row.submission_id) {
    expanded.value = null
    snapshots.value = []
    return
  }
  expanded.value = row.submission_id
  snapshots.value = []
  snapshotLoading.value = true
  try {
    const data = await fetchSubmissionSnapshots(row.submission_id)
    snapshots.value = data.items
  } catch (err) {
    error.value = err instanceof Error ? err.message : '抓拍加载失败'
  } finally {
    snapshotLoading.value = false
  }
}

function openSnapshot(id: number): void {
  // 走鉴权接口，新窗口同样带 Cookie
  window.open(snapshotFileUrl(id), '_blank', 'noopener')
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
    <AdminNav />

    <div class="head">
      <div>
        <h1 class="title">实时监控{{ exam ? ` · ${exam.title}` : '' }}</h1>
        <p class="sub">
          <template v-if="updatedAt">更新于 {{ formatDateTime(updatedAt) }} · 每 10 秒自动刷新</template>
          <template v-else>每 10 秒自动刷新</template>
        </p>
      </div>
      <div class="head__actions">
        <button class="button" type="button" @click="load()">立即刷新</button>
        <RouterLink class="button" :to="areaPath('admin', `/exams/${examId}`)">
          返回考试
        </RouterLink>
      </div>
    </div>

    <p v-if="error" class="hint hint--error">{{ error }}</p>
    <p v-if="loading" class="hint">加载中…</p>

    <template v-else-if="overview">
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

      <p v-if="!rows.length" class="hint">还没有考生开始作答。</p>

      <table v-else class="table">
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
            <th></th>
          </tr>
        </thead>
        <tbody>
          <template v-for="row in rows" :key="row.submission_id">
            <tr :class="{ 'is-anomaly': row.anomaly_count > 0, 'is-open': expanded === row.submission_id }">
              <td class="mono">{{ row.student_no }}</td>
              <td>{{ row.name }}</td>
              <td>
                <span class="badge" :class="row.online ? 'badge--online' : 'badge--offline'">
                  {{ row.status === 0 ? (row.online ? '在线' : '离线') : row.status_label }}
                </span>
              </td>
              <td class="mono">{{ row.answered_count }} / {{ row.question_count }}</td>
              <td class="mono">{{ progressLabel(row) }}</td>
              <td class="mono" :class="{ 'cell--warn': row.tab_hidden_count > 0 }">
                {{ row.tab_hidden_count }}
              </td>
              <td class="mono" :class="{ 'cell--warn': row.window_blur_count > 0 }">
                {{ row.window_blur_count }}
              </td>
              <td class="mono" :class="{ 'cell--danger': row.anomaly_count > 0 }">
                {{ row.anomaly_count }}
              </td>
              <td class="mono">{{ row.snapshot_count }}</td>
              <td>{{ screenShareLabel(row) }}</td>
              <td class="mono cell--muted">{{ formatDateTime(row.last_heartbeat_at) || '—' }}</td>
              <td>
                <button class="link" type="button" @click="toggleRow(row)">
                  {{ expanded === row.submission_id ? '收起' : '详情' }}
                </button>
              </td>
            </tr>

            <tr v-if="expanded === row.submission_id">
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
    </template>
  </ContentPage>
</template>

<style scoped>
.head {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-end;
  justify-content: space-between;
  gap: 1rem;
  margin-bottom: 1.25rem;
}

.title {
  margin: 0 0 0.3rem;
  font-size: 1.5rem;
  font-weight: 600;
}

.sub {
  margin: 0;
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.head__actions {
  display: flex;
  gap: 0.6rem;
}

.cards {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(5.5rem, 1fr));
  gap: 0.6rem;
  margin: 0 0 1.25rem;
  padding: 0;
  list-style: none;
}

.card {
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
  padding: 0.6rem 0.75rem;
  border: 1px solid var(--color-border);
  border-radius: 0.5rem;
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
  color: #9ece6a;
}

.card--warn .card__value {
  color: #e0af68;
}

.card--danger .card__value {
  color: #f7768e;
}

.table {
  width: 100%;
  border-collapse: collapse;
  font-size: 0.8125rem;
}

.table th {
  padding: 0.4rem 0.5rem;
  border-bottom: 1px solid var(--color-border);
  font-size: 0.6875rem;
  font-weight: 500;
  color: var(--color-text-muted);
  text-align: left;
  white-space: nowrap;
}

.table td {
  padding: 0.45rem 0.5rem;
  border-bottom: 1px solid rgba(255, 255, 255, 0.05);
  vertical-align: middle;
}

.table tr.is-anomaly td {
  background: rgba(247, 118, 142, 0.06);
}

.table tr.is-open td {
  background: rgba(122, 162, 247, 0.07);
}

.mono {
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-variant-numeric: tabular-nums;
}

.cell--muted {
  color: var(--color-text-muted);
  font-size: 0.6875rem;
}

.cell--warn {
  color: #e0af68;
}

.cell--danger {
  color: #f7768e;
  font-weight: 600;
}

.badge {
  padding: 0.05rem 0.45rem;
  border: 1px solid var(--color-border);
  border-radius: 999px;
  font-size: 0.6875rem;
  color: var(--color-text-muted);
  white-space: nowrap;
}

.badge--online {
  border-color: rgba(158, 206, 106, 0.6);
  color: #9ece6a;
}

.badge--offline {
  border-color: rgba(247, 118, 142, 0.5);
  color: #f7768e;
}

.detail {
  padding: 0.9rem 0.75rem 1.1rem !important;
}

.detail__grid {
  display: grid;
  grid-template-columns: minmax(14rem, 1fr) minmax(14rem, 2fr);
  gap: 1.25rem;
}

@media (max-width: 720px) {
  .detail__grid {
    grid-template-columns: 1fr;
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
  border-radius: 0.375rem;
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

.hint {
  color: var(--color-text-muted);
}

.hint--error {
  color: #f7768e;
}

.button {
  padding: 0.4rem 0.95rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: transparent;
  font-size: 0.8125rem;
  cursor: pointer;
}

.link {
  padding: 0;
  border: none;
  background: none;
  font-size: 0.8125rem;
  color: var(--color-accent);
  cursor: pointer;
}
</style>
