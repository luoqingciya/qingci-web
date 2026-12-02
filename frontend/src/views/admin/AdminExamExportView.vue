<script setup lang="ts">
/**
 * 导出中心（规划书 11.8 / 11.13 的 `/admin/exam/:id/export`）。
 *
 * 四个格式并列摆出各自「装了什么、用来干什么」，而不是四个光秃秃的按钮——
 * 老师要的是「上报要哪份、发给考生要哪份」，不是「xlsx 和 csv 有什么区别」。
 *
 * 下载**不能**用 `<a href>`：导出接口成功时返回字节流、失败时返回统一响应
 * 信封的 JSON。用 `<a href>` 时，一旦会话过期或后端报错，浏览器会直接跳到一个
 * 满屏都是 `{"code":20000,...}` 的裸 JSON 页面——用户以为「点了导出，页面坏了」。
 * 这里改成 fetch 取回，先看 `content-type` 再决定是下载还是弹错误。
 */
import { computed, onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'

import { fetchExamStats } from '../../api/exam'
import type { ExamStatistics } from '../../api/types'
import AdminNav from '../../components/AdminNav.vue'
import ContentPage from '../../components/ContentPage.vue'
import PageState from '../../components/PageState.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { downloadAuthenticatedFile } from '../../utils/download'
import { areaPath } from '../../utils/nav'

const route = useRoute()
const examId = computed(() => Number(route.params.id))

const data = ref<ExamStatistics | null>(null)
const loading = ref(true)
const error = ref<string | null>(null)

interface ExportOption {
  key: string
  name: string
  suffix: string
  contents: string
  purpose: string
}

const OPTIONS: ExportOption[] = [
  {
    key: 'xlsx',
    name: 'Excel 工作簿',
    suffix: '.xlsx',
    contents: '四张表：总成绩 / 题目分析 / 知识点分析 / 行为异常',
    purpose: '归档、上报',
  },
  {
    key: 'csv',
    name: '总成绩单',
    suffix: '.csv',
    contents: '学号、姓名、总分、排名、百分位、切屏与抓拍次数、提交时间',
    purpose: '快速处理（Excel 可直接打开）',
  },
  {
    key: 'json',
    name: '完整原始数据',
    suffix: '.json',
    contents: '统计结果 + 题库原文 + 逐题作答明细与判分字段',
    purpose: '二次分析、数据备份',
  },
]

function exportUrl(key: string): string {
  return `/api/exam/exams/${examId.value}/export/${key}`
}

const downloading = ref<string | null>(null)
const downloadError = ref<string | null>(null)

/**
 * 下载一个导出文件。
 *
 * 失败时把后端的 `message` 原样显示在页面上（会话过期会给出 20000 的提示），
 * 绝不把用户送到一个裸 JSON 页面。
 */
async function download(option: ExportOption): Promise<void> {
  downloading.value = option.key
  downloadError.value = null
  try {
    const fallback = `${data.value?.exam.title ?? '考试'}-${option.name}${option.suffix}`
    await downloadAuthenticatedFile(exportUrl(option.key), fallback)
  } catch (err) {
    downloadError.value = err instanceof Error ? err.message : '导出失败'
  } finally {
    downloading.value = null
  }
}

const summaryLine = computed(() => {
  const payload = data.value
  if (!payload) return ''
  const { summary } = payload
  return `${summary.participant_count} 人应考 · ${summary.submitted_count} 人交卷 · ${payload.questions.length} 道题`
})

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
  setPageMeta({ title: '导出中心' })
  void load()
})
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <div class="head">
      <div>
        <h1 class="title">导出{{ data ? ` · ${data.exam.title}` : '' }}</h1>
        <p v-if="summaryLine" class="sub">{{ summaryLine }}</p>
      </div>
      <RouterLink class="button button--sm" :to="areaPath('admin', `/exams/${examId}`)">
        返回考试
      </RouterLink>
    </div>

    <PageState v-if="loading" kind="loading" title="正在加载导出信息" />
    <PageState
      v-else-if="error"
      kind="error"
      title="导出信息加载失败"
      :description="error"
      action-label="重试"
      @action="load"
    />

    <template v-else-if="data">
      <p v-if="downloadError" class="hint hint--error">{{ downloadError }}</p>
      <p v-if="data.summary.pending_review_count" class="notice">
        还有 {{ data.summary.pending_review_count }} 份答卷待评判，导出的分数为<strong>暂定值</strong>。
      </p>

      <ul class="options">
        <li v-for="option in OPTIONS" :key="option.key" class="option">
          <div class="option__main">
            <p class="option__name">
              {{ option.name }}
              <span class="option__suffix">{{ option.suffix }}</span>
            </p>
            <p class="option__contents">{{ option.contents }}</p>
            <p class="option__purpose">用途：{{ option.purpose }}</p>
          </div>
          <button
            class="button button--sm button--primary"
            type="button"
            :disabled="downloading !== null"
            @click="download(option)"
          >
            {{ downloading === option.key ? '生成中…' : '下载' }}
          </button>
        </li>
      </ul>

      <section class="panel">
        <h2 class="panel__title">单人成绩报告</h2>
        <p class="panel__text">
          每位考生一份 PDF（含知识点雷达图、逐题明细与监考数据），
          在「成绩与评判」页点开某位考生后即可导出，也可在此按需下载。
        </p>
        <RouterLink
          class="button button--sm"
          :to="areaPath('admin', `/exams/${examId}/submissions`)"
        >
          去成绩与评判页导出
        </RouterLink>
      </section>

      <p class="footnote">
        抓拍图片涉及考生屏幕内容，Excel 的「行为异常」表里给出的是链接，
        需要管理员登录后在系统内查看，不提供匿名直链。
      </p>
    </template>
  </ContentPage>
</template>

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

.options {
  margin: 0 0 1rem;
  padding: 0;
  list-style: none;
}

.option {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 1rem;
  padding: 0.9rem 1rem;
  margin-bottom: 0.6rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius);
}

.option__main {
  flex: 1;
  min-width: 14rem;
}

.option__name {
  margin: 0 0 0.3rem;
  font-size: 0.9375rem;
  font-weight: 600;
}

.option__suffix {
  margin-left: 0.4rem;
  font-size: 0.75rem;
  font-weight: 400;
  color: var(--color-text-muted);
}

.option__contents {
  margin: 0 0 0.25rem;
  font-size: 0.8125rem;
  line-height: 1.7;
  color: var(--color-text-muted);
}

.option__purpose {
  margin: 0;
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.panel {
  margin-bottom: 1rem;
  padding: 0.9rem 1rem 1.1rem;
}

.panel__title {
  margin: 0 0 0.5rem;
  font-size: 0.9375rem;
  font-weight: 600;
}

.panel__text {
  margin: 0 0 0.8rem;
  font-size: 0.8125rem;
  line-height: 1.7;
  color: var(--color-text-muted);
}

.footnote {
  margin: 0;
  font-size: 0.6875rem;
  line-height: 1.7;
  color: var(--color-text-muted);
}

.button {
  white-space: nowrap;
}

</style>
