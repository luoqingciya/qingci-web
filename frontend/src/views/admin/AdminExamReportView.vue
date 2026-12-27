<script setup lang="ts">
/**
 * 单人成绩报告（规划书 11.7 / 11.13 的 `/admin/exam/:id/report/:sid`）。
 *
 * 与「成绩与评判」页的分工：那边面向**批改**（逐题打分、写评语），
 * 这边面向**看懂一个学生**——排名、百分位、知识点雷达、耗时分布与监考数据。
 *
 * 两个取舍：
 *
 * - **知识点雷达需要至少 3 个标签**才画。少于 3 个点时雷达会退化成一条线，
 *   反而比列表更难读，因此改为直接列掌握度。
 * - **有待评判题目时给出提示**。报告里的总分此时偏低，不说明会被当成真实成绩。
 */
import { computed, onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'

import { API_BASE } from '../../api/client'
import { fetchStudentReport, snapshotFileUrl } from '../../api/exam'
import type { StudentReport } from '../../api/types'
import ContentPage from '../../components/ContentPage.vue'
import PageState from '../../components/PageState.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { readChartTheme, useChart, type ChartOption } from '../../composables/useEcharts'
import { useSiteStore } from '../../stores/site'
import { downloadAuthenticatedFile } from '../../utils/download'
import { formatDateTime } from '../../utils/format'
import { areaPath } from '../../utils/nav'

/** 雷达图少于 3 个维度会退化成一条线，不如用列表。 */
const MIN_RADAR_AXES = 3

const route = useRoute()
const site = useSiteStore()
const examId = computed(() => Number(route.params.id))
const submissionId = computed(() => Number(route.params.sid))

const report = ref<StudentReport | null>(null)
const loading = ref(true)
const error = ref<string | null>(null)
const downloading = ref(false)
const downloadError = ref<string | null>(null)

const knowledge = computed(() => report.value?.knowledge ?? [])
const radarReady = computed(() => knowledge.value.length >= MIN_RADAR_AXES)
const reportPdfUrl = computed(
  () => `${API_BASE}/exam/exams/${examId.value}/report/${submissionId.value}/pdf`,
)
const pendingCount = computed(
  () => report.value?.answers.filter((item) => item.needs_manual_review).length ?? 0,
)
const unansweredCount = computed(
  () => report.value?.answers.filter((item) => !item.answered).length ?? 0,
)

const radarRef = ref<HTMLElement | null>(null)

const radarOption = computed<ChartOption>(() => {
  void site.config?.theme
  const theme = readChartTheme()
  return {
    backgroundColor: 'transparent',
    tooltip: {},
    radar: {
      indicator: knowledge.value.map((item) => ({ name: item.tag, max: 100 })),
      radius: '66%',
      axisName: { color: theme.muted, fontSize: 11 },
      splitLine: { lineStyle: { color: theme.border } },
      splitArea: { areaStyle: { color: ['transparent'] } },
      axisLine: { lineStyle: { color: theme.border } },
    },
    series: [
      {
        type: 'radar',
        symbolSize: 5,
        data: [
          {
            value: knowledge.value.map((item) => item.mastery ?? 0),
            name: '掌握度',
            lineStyle: { color: theme.accent, width: 2 },
            itemStyle: { color: theme.accent },
            areaStyle: { color: theme.accentArea },
          },
        ],
      },
    ],
  }
})

useChart(radarRef, radarOption)

function percent(value: number | null): string {
  return value === null ? '—' : `${value}%`
}

function duration(seconds: number | null): string {
  if (seconds === null || seconds <= 0) return '—'
  const minutes = Math.floor(seconds / 60)
  const rest = seconds % 60
  return minutes > 0 ? `${minutes}分${rest}秒` : `${rest}秒`
}

function scoreTone(earned: number, full: number): string {
  if (full <= 0) return ''
  const ratio = earned / full
  if (ratio >= 0.9) return 'tone--ok'
  if (ratio >= 0.6) return 'tone--accent'
  if (ratio > 0) return 'tone--warn'
  return 'tone--danger'
}

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    report.value = await fetchStudentReport(examId.value, submissionId.value)
    setPageMeta({
      title: `${report.value.name} · 成绩报告`,
    })
  } catch (err) {
    error.value = err instanceof Error ? err.message : '加载失败'
  } finally {
    loading.value = false
  }
}

async function downloadPdf(): Promise<void> {
  downloading.value = true
  downloadError.value = null
  try {
    const fallback = `${report.value?.name ?? '考生'}-${report.value?.exam.title ?? '成绩报告'}.pdf`
    await downloadAuthenticatedFile(reportPdfUrl.value, fallback)
  } catch (err) {
    downloadError.value = err instanceof Error ? err.message : 'PDF 下载失败'
  } finally {
    downloading.value = false
  }
}

onMounted(() => {
  void load()
})
</script>

<template>
  <ContentPage area="admin">

    <div class="head">
      <div>
        <h1 class="title">
          <template v-if="report">{{ report.name }} 的成绩报告</template>
          <template v-else>成绩报告</template>
        </h1>
        <p v-if="report" class="sub">
          <span class="mono">{{ report.student_no }}</span>
          · {{ report.exam.title }}
        </p>
      </div>
      <div class="head__actions">
        <button
          class="button button--sm button--primary"
          type="button"
          :disabled="downloading"
          @click="downloadPdf"
        >
          {{ downloading ? '导出中…' : '下载 PDF' }}
        </button>
        <RouterLink class="button button--sm" :to="areaPath('admin', `/exams/${examId}/submissions`)">
          返回成绩与评判
        </RouterLink>
      </div>
    </div>

    <p v-if="downloadError" class="hint hint--error">{{ downloadError }}</p>
    <PageState v-if="loading" kind="loading" title="正在加载成绩报告" />
    <PageState
      v-else-if="error"
      kind="error"
      title="成绩报告加载失败"
      :description="error"
      action-label="重试"
      @action="load"
    />

    <template v-else-if="report">
      <p v-if="pendingCount" class="notice">
        还有 {{ pendingCount }} 题待人工评判，当前总分为<strong>暂定值</strong>。
      </p>

      <ul class="cards">
        <li class="card card--accent">
          <span class="card__value">{{ report.total_score }} / {{ report.max_score }}</span>
          <span class="card__label">总分</span>
        </li>
        <li class="card">
          <span class="card__value">{{ report.rank }} / {{ report.total_students }}</span>
          <span class="card__label">名次</span>
        </li>
        <li class="card">
          <span class="card__value">{{ percent(report.percentile) }}</span>
          <span class="card__label">超过的考生比例</span>
        </li>
        <li class="card">
          <span class="card__value">{{ duration(report.time_spent_sec) }}</span>
          <span class="card__label">答题耗时</span>
        </li>
        <li class="card">
          <span class="card__value">{{ report.answers.length - unansweredCount }}</span>
          <span class="card__label">已作答 / 共 {{ report.answers.length }} 题</span>
        </li>
      </ul>

      <div class="panels">
        <section class="panel">
          <h2 class="panel__title">知识点掌握度</h2>
          <p v-if="!knowledge.length" class="hint">题目未标注知识点。</p>
          <div v-else-if="radarReady" ref="radarRef" class="chart"></div>
          <ul v-else class="bars">
            <li v-for="item in knowledge" :key="item.tag">
              <span class="bars__tag">{{ item.tag }}</span>
              <span class="bars__track">
                <span class="bars__fill" :style="{ width: `${item.mastery ?? 0}%` }"></span>
              </span>
              <span class="mono bars__value">{{ percent(item.mastery) }}</span>
            </li>
          </ul>
        </section>

        <section class="panel">
          <h2 class="panel__title">监考数据</h2>
          <ul class="facts">
            <li><span>切屏</span>{{ report.proctor.tab_hidden_count }} 次</li>
            <li><span>失焦</span>{{ report.proctor.window_blur_count }} 次</li>
            <li>
              <span>异常合计</span>
              <span :class="{ 'tone--danger': report.proctor.anomaly_count > 0 }">
                {{ report.proctor.anomaly_count }} 次
              </span>
            </li>
            <li><span>抓拍</span>{{ report.proctor.snapshot_count }} 张</li>
            <li><span>提交时间</span>{{ formatDateTime(report.submitted_at) || '—' }}</li>
          </ul>
          <template v-if="report.proctor.latest_snapshot">
            <p class="panel__sub">最近抓拍</p>
            <a
              :href="snapshotFileUrl(report.proctor.latest_snapshot.id)"
              target="_blank"
              rel="noopener"
            >
              <img
                class="shot"
                :src="snapshotFileUrl(report.proctor.latest_snapshot.id)"
                alt="最近抓拍"
                loading="lazy"
              />
            </a>
          </template>
          <p v-else class="hint">没有抓拍记录（可能未授权屏幕共享）。</p>
        </section>
      </div>

      <section class="panel">
        <h2 class="panel__title">逐题明细</h2>
        <div class="table-wrap table-wrap--flush exam-table">
        <table class="table">
          <thead>
            <tr>
              <th>题号</th>
              <th>题型</th>
              <th>得分</th>
              <th>耗时</th>
              <th>考生作答</th>
              <th>参考答案</th>
              <th>评语</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="item in report.answers" :key="item.question_id">
              <td class="mono question-no">{{ item.order_no }}</td>
              <td class="question-type">{{ item.type_label }}</td>
              <td class="mono" data-label="得分" :class="scoreTone(item.earned, item.score)">
                {{ item.earned }} / {{ item.score }}
              </td>
              <td class="mono" data-label="耗时">{{ duration(item.time_spent_sec) }}</td>
              <td class="cell--answer full" data-label="考生作答">{{ item.user_answer || '（未作答）' }}</td>
              <td class="cell--answer cell--muted full" data-label="参考答案">{{ item.reference_answer || '（无）' }}</td>
              <td class="cell--answer full" data-label="评语">
                <template v-if="item.needs_manual_review">
                  <span class="tone--warn">待评判</span>
                </template>
                <template v-else>{{ item.reviewer_comment || '—' }}</template>
              </td>
            </tr>
          </tbody>
        </table>
        </div>
        <p class="footnote">
          切题时记录每题耗时，未上报时显示为「—」。
        </p>
      </section>
    </template>
  </ContentPage>
</template>

<style scoped src="./examTable.css"></style>
<style scoped>
.sub {
  margin: 0;
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.notice {
  margin: 0 0 1.1rem;
  padding: 0.6rem 0.8rem;
  font-size: 0.8125rem;
}

.cards {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(8.5rem, 1fr));
  gap: var(--grid-gutter);
  margin: 0 0 var(--space-6);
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

.card--accent .card__value {
  color: var(--color-accent);
}

@media (max-width: 36rem) {
  .cards { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .cards .card:last-child {
    grid-column: 1 / -1;
    flex-direction: row;
    justify-content: center;
    align-items: baseline;
    gap: .5rem;
  }
}

.panels {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(20rem, 100%), 1fr));
  gap: var(--grid-gutter);
  margin-bottom: var(--space-4);
}

.panel {
  margin-bottom: var(--space-4);
  padding: var(--space-4) var(--space-5) var(--space-5);
}

.panel__title {
  margin: 0 0 0.7rem;
  font-size: 0.9375rem;
  font-weight: 600;
}

.panel__sub {
  margin: 0.9rem 0 0.4rem;
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.chart {
  width: 100%;
  height: 14rem;
}

.bars {
  margin: 0;
  padding: 0;
  list-style: none;
}

.bars li {
  display: flex;
  align-items: center;
  gap: 0.6rem;
  margin-bottom: 0.5rem;
  font-size: 0.8125rem;
}

.bars__tag {
  flex: 0 0 6rem;
}

.bars__track {
  flex: 1;
  height: 0.5rem;
  border-radius: var(--radius-pill);
  background: var(--color-border-soft);
  overflow: hidden;
}

.bars__fill {
  display: block;
  height: 100%;
  background: var(--color-accent);
}

.bars__value {
  flex: 0 0 3.5rem;
  text-align: right;
  color: var(--color-text-muted);
}

.facts {
  margin: 0;
  padding: 0;
  list-style: none;
  font-size: 0.8125rem;
}

.facts li {
  display: flex;
  justify-content: space-between;
  padding: 0.3rem 0;
  border-bottom: 1px solid var(--color-border-soft);
}

.facts li span:first-child {
  color: var(--color-text-muted);
}

.shot {
  width: 100%;
  max-width: 18rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: #000;
}

.table td { vertical-align: top; }

.cell--answer {
  max-width: 18rem;
  white-space: pre-wrap;
  word-break: break-word;
}

.cell--muted {
  color: var(--color-text-muted);
}

.tone--ok {
  color: var(--color-ok);
}

.tone--accent {
  color: var(--color-accent);
}

.tone--warn {
  color: var(--color-warn);
}

.tone--danger {
  color: var(--color-danger);
}

.footnote {
  margin: 0.7rem 0 0;
  font-size: 0.6875rem;
  color: var(--color-text-muted);
}

.button {
  white-space: nowrap;
}

.head__actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.6rem;
}

</style>
