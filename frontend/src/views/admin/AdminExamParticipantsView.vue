<script setup lang="ts">
/** 考生名单（规划书 11.3）：导入 CSV / Excel、查看与移除。 */
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'

import {
  PARTICIPANT_TEMPLATE_XLSX,
  deleteParticipant,
  fetchExam,
  fetchParticipants,
  importParticipantsFile,
} from '../../api/exam'
import type { Exam, Participant } from '../../api/types'
import { SUBMISSION_STATUS } from '../../api/types'
import AdminNav from '../../components/AdminNav.vue'
import Pagination from '../../components/Pagination.vue'
import ContentPage from '../../components/ContentPage.vue'
import FileUploader from '../../components/FileUploader.vue'
import PageState from '../../components/PageState.vue'
import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
import { areaPath } from '../../utils/nav'
import { useToast } from '../../composables/useToast'

const route = useRoute()
const toast = useToast()
const router = useRouter()

const dialog = useDialog()
const examId = computed(() => Number(route.params.id))

/** 每页条数；翻页靠 URL query，与考试列表同一套做法 */
const PAGE_SIZE = 20
const page = computed(() => Number(route.query.page ?? 1) || 1)
const total = ref(0)
const totalPages = computed(() => Math.max(1, Math.ceil(total.value / PAGE_SIZE)))

const exam = ref<Exam | null>(null)
const participants = ref<Participant[]>([])
const loading = ref(true)
const busy = ref(false)
const replaceOnImport = ref(false)
const error = ref<string | null>(null)

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    const [detail, data] = await Promise.all([
      fetchExam(examId.value),
      fetchParticipants(examId.value, { page: page.value, page_size: PAGE_SIZE }),
    ])
    exam.value = detail
    participants.value = data.items
    total.value = data.total
  } catch (err) {
    error.value = err instanceof Error ? err.message : '加载失败'
  } finally {
    loading.value = false
  }
}

async function importFile(files: File[]): Promise<void> {
  const file = files[0]
  if (!file) return

  busy.value = true
  error.value = null
  try {
    const result = await importParticipantsFile(
      examId.value,
      file,
      replaceOnImport.value,
    )
    toast.success(`已导入 ${result.imported} 人，跳过重复 ${result.skipped} 人，当前共 ${result.total} 人`)
    await load()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '导入失败'
  } finally {
    busy.value = false
  }
}

async function remove(participant: Participant): Promise<void> {
  if (
      !(await dialog.confirm({
        title: `移除考生「${participant.name}」？`,
        message: '移除后该考生将无法再进入这场考试。',
        tone: 'danger',
        confirmText: '移除',
      }))
    )
      return
  busy.value = true
  error.value = null
  try {
    await deleteParticipant(examId.value, participant.id)
    await load()
  } catch (err) {
    // 已有答卷的考生不允许移除，后端会给出原因
    error.value = err instanceof Error ? err.message : '移除失败'
  } finally {
    busy.value = false
  }
}

function statusLabel(participant: Participant): string {
  if (!participant.has_submission) return '未作答'
  if (participant.submission_status === SUBMISSION_STATUS.IN_PROGRESS) return '进行中'
  if (participant.submission_status === SUBMISSION_STATUS.PENDING_REVIEW) return '待评判'
  return '已完成'
}

onMounted(() => {
  setPageMeta({ title: '考生名单' })
  void load()
})

// 翻页只改 URL query，由这里触发重新加载（与考试列表同一套做法）
watch(() => route.query, load)
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <div class="head">
      <h1 class="title">考生名单{{ exam ? ` · ${exam.title}` : '' }}</h1>
      <RouterLink class="button button--sm" :to="areaPath('admin', `/exams/${examId}`)">
        返回考试
      </RouterLink>
    </div>

    <section class="block">
      <p class="hint">
        支持 .csv 与 .xlsx，表头需包含「姓名」与「学号」（也接受 name / student_no）。
        可下载
        <a class="link" :href="PARTICIPANT_TEMPLATE_XLSX" download>名单模板</a>。
        学号在考试内唯一，重复行会被跳过。
      </p>

      <div class="actions">
        <label class="checkbox">
          <input v-model="replaceOnImport" type="checkbox" />
          <span>先清空已有名单</span>
        </label>
      </div>

      <FileUploader
        accept=".csv,.xlsx"
        :disabled="busy"
        label="选择名单文件，或拖拽到此处"
        hint="支持 .csv / .xlsx，表头可为「姓名/学号」或 name/student_no"
        @select="importFile"
      />
    </section>

    <p v-if="error && participants.length" class="hint hint--error">{{ error }}</p>
    <PageState v-if="loading" kind="loading" title="正在加载考生名单" />
    <PageState
      v-else-if="error"
      kind="error"
      title="名单操作失败"
      :description="error"
      action-label="重新加载"
      @action="load"
    />
    <PageState
      v-else-if="!participants.length"
      kind="empty"
      title="还没有考生名单"
      description="可以在上方批量导入 Excel/CSV 名单，或手动逐个添加。"
    />

    <div v-else class="table-wrap">
    <table class="table">
      <thead>
        <tr>
          <th>学号</th>
          <th>姓名</th>
          <th>状态</th>
          <th>操作</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="participant in participants" :key="participant.id">
          <td class="mono">{{ participant.student_no }}</td>
          <td>{{ participant.name }}</td>
          <td>
            <span class="badge" :class="{ 'badge--on': participant.has_submission }">
              {{ statusLabel(participant) }}
            </span>
          </td>
          <td>
            <button
              class="link link--danger"
              type="button"
              :disabled="busy || participant.has_submission"
              @click="remove(participant)"
            >
              移除
            </button>
          </td>
        </tr>
      </tbody>
    </table>
    </div>

    <p v-if="!loading && total" class="total">
      共 {{ total }} 人
    </p>

    <Pagination
      :page="page"
      :total-pages="totalPages"
      @change="router.push({ query: { ...route.query, page: $event } })"
    />
  </ContentPage>
</template>

<style scoped>
.block {
  margin-bottom: 1.5rem;
}

.actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.75rem;
}

.checkbox {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}

.table {
  width: 100%;
  border-collapse: collapse;
  font-size: 0.875rem;
}

.table th {
  padding: 0.5rem;
}

.table td {
  padding: 0.6rem 0.5rem;
}

.badge {
  padding: 0.05rem 0.45rem;
  font-size: 0.6875rem;
}

.total {
  margin-top: 1rem;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}

/* 分页：与考试列表同一套外观（`.pager__button` 的视觉由全局基础组件层提供） */
</style>
