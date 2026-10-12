<script setup lang="ts">
/**
 * 统计分析页（规划书 11.7 / 11.13 的 `/admin/exam/:id/stats`）。
 *
 * 后端每次请求都**实时计算**（重新评分后立刻反映），因此本页只需在进入时拉一次，
 * 不做轮询——统计不是实时数据，轮询纯属浪费。
 *
 * 三个展示取舍：
 *
 * - **待评判 > 0 时顶部显式提示「暂定值」**。待评判答卷已计入统计，但主观题没分，
 *   平均分与及格率会偏低；不提示的话老师会误读。
 * - **区分度给结论而不只给数字**。0.42 对非教育测量的使用者没有意义，
 *   因此同时给出「优秀/良好/尚可/偏低/题目存疑」。
 * - **异常行为只标记不判定**。机房共用出口 IP 是常态，一个 IP 下几十个学号很正常；
 *   真正可疑的是「同一 IP 且同一指纹」下出现多个学号，单独分组强调。
 */
import { computed, onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'

import { fetchExamStats } from '../../api/exam'
import type { ExamStatistics } from '../../api/types'
import AdminNav from '../../components/AdminNav.vue'
import ContentPage from '../../components/ContentPage.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import {
  BAND_COLORS,
  CHART_THEME,
  describeDiscrimination,
  useChart,
  type ChartOption,
} from '../../composables/useEcharts'
import { areaPath } from '../../utils/nav'

const route = useRoute()
const examId = computed(() => Number(route.params.id))

const data = ref<ExamStatistics | null>(null)
const loading = ref(true)
const error = ref<string | null>(null)

const summary = computed(() => data.value?.summary ?? null)
const questions = computed(() => data.value?.questions ?? [])
const knowledge = computed(() => data.value?.knowledge ?? [])
const shared = computed(() => data.value?.shared_identities ?? null)

const isProvisional = computed(() => (summary.value?.pending_review_count ?? 0) > 0)

const cards = computed(() => {
  const item = summary.value
  if (!item) return []
  const percent = (value: number | null) => (value === null ? '—' : `${value}%`)
  const score = (value: number | null) => (value === null ? '—' : String(value))
  return [
    { label: '应考', value: String(item.participant_count) },
    { label: '已交卷', value: String(item.submitted_count) },
    { label: '参考率', value: percent(item.participation_rate) },
    { label: '平均分', value: score(item.avg_score), tone: 'accent' },
    { label: '中位数', value: score(item.median_score) },
    { label: '标准差', value: score(item.std_score) },
    { label: '最高分', value: score(item.highest_score), tone: 'ok' },
    { label: '最低分', value: score(item.lowest_score), tone: 'danger' },
    {
      label: `及格率（≥${item.pass_score}）`,
      value: percent(item.pass_rate),
      tone: 'accent',
    },
  ]
})

// ---------------- 图表 ----------------

const bandRef = ref<HTMLElement | null>(null)
const knowledgeRef = ref<HTMLElement | null>(null)

const bandOption = computed<ChartOption>(() => {
  const bands = summary.value?.score_distribution ?? []
  return {
    backgroundColor: 'transparent',
    tooltip: { trigger: 'axis', axisPointer: { type: 'shadow' } },
    grid: { left: 44, right: 16, top: 20, bottom: 30 },
    xAxis: {
      type: 'category',
      data: bands.map((band) => band.label),
      axisLabel: { color: CHART_THEME.muted, fontSize: 11 },
      axisLine: { lineStyle: { color: CHART_THEME.border } },
      axisTick: { show: false },
    },
    yAxis: {
      type: 'value',
      minInterval: 1,
      axisLabel: { color: CHART_THEME.muted, fontSize: 11 },
      splitLine: { lineStyle: { color: CHART_THEME.border } },
    },
    series: [
      {
        type: 'bar',
        barMaxWidth: 46,
        data: bands.map((band, index) => ({
          value: band.count,
          itemStyle: { color: BAND_COLORS[index] ?? CHART_THEME.accent },
        })),
        label: {
          show: true,
          position: 'top',
          color: CHART_THEME.text,
          fontSize: 11,
        },
      },
    ],
  }
})

const knowledgeOption = computed<ChartOption>(() => {
  // ECharts 的类目轴自下而上绘制，倒序后最薄弱的才会出现在最上方
  const rows = [...knowledge.value].reverse()
  return {
    backgroundColor: 'transparent',
    tooltip: {
      trigger: 'axis',
      axisPointer: { type: 'shadow' },
      valueFormatter: (value: unknown) => `${value}%`,
    },
    grid: { left: 96, right: 44, top: 16, bottom: 26 },
    xAxis: {
      type: 'value',
      max: 100,
      axisLabel: { formatter: '{value}%', color: CHART_THEME.muted, fontSize: 11 },
      splitLine: { lineStyle: { color: CHART_THEME.border } },
    },
    yAxis: {
      type: 'category',
      data: rows.map((row) => row.tag),
      axisLabel: { color: CHART_THEME.muted, fontSize: 11 },
      axisLine: { lineStyle: { color: CHART_THEME.border } },
      axisTick: { show: false },
    },
    series: [
      {
        type: 'bar',
        barMaxWidth: 18,
        data: rows.map((row) => ({
          value: row.mastery ?? 0,
          itemStyle: {
            color: (row.mastery ?? 0) >= 60 ? CHART_THEME.ok : CHART_THEME.warn,
          },
        })),
        label: {
          show: true,
          position: 'right',
          formatter: '{c}%',
          color: CHART_THEME.muted,
          fontSize: 11,
        },
      },
    ],
  }
})

useChart(bandRef, bandOption)
useChart(knowledgeRef, knowledgeOption)

// ---------------- 展示辅助 ----------------

function percent(value: number | null): string {
  return value === null ? '—' : `${value}%`
}

function number(value: number | null): string {
  return value === null ? '—' : String(value)
}

function discriminationText(value: number | null): string {
  if (value === null) return '样本不足'
  return `${value}（${describeDiscrimination(value).label}）`
}

function discriminationTone(value: number | null): string {
  return describeDiscrimination(value).tone
}

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    data.value = await fetchExamStats(examId.value)
  } catch (err) {
    error.value = err instanceof Error ? err.message : '加载失败'
  } finally {
    loading.value = false
  }
}

onMounted(() => {
  setPageMeta({ title: '统计分析' })
  void load()
})
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <div class="head">
      <div>
        <h1 class="title">统计分析{{ data ? ` · ${data.exam.title}` : '' }}</h1>
        <p class="sub">统计口径：已交卷的答卷；仍在作答的不计入。</p>
      </div>
      <div class="head__actions">
        <button class="button" type="button" :disabled="loading" @click="load">重新计算</button>
        <RouterLink class="button" :to="areaPath('admin', `/exams/${examId}`)">
          返回考试
        </RouterLink>
      </div>
    </div>

    <p v-if="error" class="hint hint--error">{{ error }}</p>
    <p v-else-if="loading" class="hint">加载中…</p>

    <template v-else-if="data && summary">
      <p v-if="isProvisional" class="notice">
        还有 {{ summary.pending_review_count }} 份答卷待评判，主观题尚未计分，
        下面的平均分与及格率为<strong>暂定值</strong>。
      </p>

      <ul class="cards">
        <li
          v-for="card in cards"
          :key="card.label"
          class="card"
          :class="card.tone ? `card--${card.tone}` : ''"
        >
          <span class="card__value">{{ card.value }}</span>
          <span class="card__label">{{ card.label }}</span>
        </li>
      </ul>

      <p v-if="!summary.submitted_count" class="hint">还没有已交卷的答卷，暂时没有可分析的数据。</p>

      <template v-else>
        <div class="panels">
          <section class="panel">
            <h2 class="panel__title">分数段分布</h2>
            <div ref="bandRef" class="chart"></div>
          </section>
          <section class="panel">
            <h2 class="panel__title">知识点掌握度</h2>
            <p v-if="!knowledge.length" class="hint">题目未标注知识点。</p>
            <div v-else ref="knowledgeRef" class="chart"></div>
          </section>
        </div>

        <section class="panel">
          <h2 class="panel__title">题目分析</h2>
          <table class="table">
            <thead>
              <tr>
                <th>题号</th>
                <th>题型</th>
                <th>满分</th>
                <th>作答</th>
                <th>答对</th>
                <th>正确率</th>
                <th>平均分</th>
                <th>得分率</th>
                <th>区分度</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="row in questions" :key="row.question_id">
                <td class="mono">{{ row.order_no }}</td>
                <td>{{ row.type }}</td>
                <td class="mono">{{ row.score }}</td>
                <td class="mono">{{ row.answered_count }}</td>
                <td class="mono">{{ row.correct_count }}</td>
                <td class="mono">{{ percent(row.correct_rate) }}</td>
                <td class="mono">{{ number(row.avg_score) }}</td>
                <td class="mono">{{ percent(row.avg_score_rate) }}</td>
                <td class="mono" :class="`tone--${discriminationTone(row.discrimination)}`">
                  {{ discriminationText(row.discrimination) }}
                </td>
              </tr>
            </tbody>
          </table>
          <p class="footnote">
            正确率的分母是已交卷人数（漏答算没答对）；区分度 = 高分组得分率 − 低分组得分率，两组各取 27%。
          </p>
        </section>

        <section v-if="knowledge.length" class="panel">
          <h2 class="panel__title">知识点分析</h2>
          <table class="table">
            <thead>
              <tr>
                <th>知识点</th>
                <th>题目数</th>
                <th>作答人次</th>
                <th>满分合计</th>
                <th>得分合计</th>
                <th>掌握度</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="row in knowledge" :key="row.tag">
                <td>{{ row.tag }}</td>
                <td class="mono">{{ row.question_count }}</td>
                <td class="mono">{{ row.answered_count }}</td>
                <td class="mono">{{ row.max_score }}</td>
                <td class="mono">{{ row.earned }}</td>
                <td class="mono">{{ percent(row.mastery) }}</td>
              </tr>
            </tbody>
          </table>
          <p class="footnote">
            多标签题目的满分在每个标签下都完整计入，因此「满分合计」会大于卷面总分；掌握度是比率，不受影响。
          </p>
        </section>

        <section v-if="shared" class="panel">
          <h2 class="panel__title">行为异常标记</h2>

          <template v-if="shared.strong_groups.length">
            <p class="hint hint--error">
              以下记录中，同一 IP <strong>且</strong>同一设备指纹下出现了多个学号，
              意味着同一台设备换了学号登录，建议重点核实。
            </p>
            <ul class="flags">
              <li v-for="group in shared.strong_groups" :key="`${group.ip}-${group.fingerprint}`">
                <span class="mono">{{ group.ip }}</span>
                <span class="mono flags__fp">{{ group.fingerprint }}</span>
                <span>{{ group.student_nos.join('、') }}</span>
              </li>
            </ul>
          </template>

          <p v-if="shared.ip_groups.length" class="hint">
            共用出口 IP（{{ shared.ip_groups.length }} 组）：机房或同一网络下多人共用 IP 属正常现象，
            仅作记录，不视为异常。
          </p>
          <ul v-if="shared.ip_groups.length" class="flags flags--muted">
            <li v-for="group in shared.ip_groups" :key="group.ip">
              <span class="mono">{{ group.ip }}</span>
              <span>{{ group.student_nos.join('、') }}</span>
            </li>
          </ul>

          <p v-if="!shared.flagged_student_nos.length" class="hint">
            未发现同一 IP 或同一设备指纹下出现多个学号。
          </p>
        </section>
      </template>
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

.notice {
  margin: 0 0 1.1rem;
  padding: 0.6rem 0.8rem;
  border: 1px solid rgba(224, 175, 104, 0.5);
  border-radius: 0.375rem;
  font-size: 0.8125rem;
  color: #e0af68;
}

.cards {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(6.5rem, 1fr));
  gap: 0.6rem;
  margin: 0 0 1.4rem;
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

.card--accent .card__value {
  color: var(--color-accent);
}

.card--ok .card__value {
  color: #9ece6a;
}

.card--danger .card__value {
  color: #f7768e;
}

.panels {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(20rem, 1fr));
  gap: 1rem;
  margin-bottom: 1rem;
}

.panel {
  margin-bottom: 1rem;
  padding: 0.9rem 1rem 1.1rem;
  border: 1px solid var(--color-border);
  border-radius: 0.5rem;
}

.panel__title {
  margin: 0 0 0.7rem;
  font-size: 0.9375rem;
  font-weight: 600;
}

.chart {
  width: 100%;
  height: 15rem;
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
  padding: 0.42rem 0.5rem;
  border-bottom: 1px solid rgba(255, 255, 255, 0.05);
}

.mono {
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-variant-numeric: tabular-nums;
}

.tone--ok {
  color: #9ece6a;
}

.tone--warn {
  color: #e0af68;
}

.tone--danger {
  color: #f7768e;
}

.tone--muted {
  color: var(--color-text-muted);
}

.footnote {
  margin: 0.7rem 0 0;
  font-size: 0.6875rem;
  color: var(--color-text-muted);
}

.flags {
  margin: 0.5rem 0 1rem;
  padding: 0;
  list-style: none;
  font-size: 0.8125rem;
}

.flags li {
  display: flex;
  flex-wrap: wrap;
  gap: 0.6rem;
  padding: 0.3rem 0;
  border-bottom: 1px solid rgba(255, 255, 255, 0.05);
}

.flags--muted {
  color: var(--color-text-muted);
}

.flags__fp {
  font-size: 0.6875rem;
  color: var(--color-text-muted);
}

.hint {
  margin: 0.4rem 0;
  font-size: 0.8125rem;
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

.button:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}
</style>
