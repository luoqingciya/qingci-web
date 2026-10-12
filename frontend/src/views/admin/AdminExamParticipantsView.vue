<script setup lang="ts">
/** 考生名单（规划书 11.3）：导入 CSV / Excel、查看与移除。 */
import { computed, onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'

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
import ContentPage from '../../components/ContentPage.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { areaPath } from '../../utils/nav'

const route = useRoute()
const examId = computed(() => Number(route.params.id))

const exam = ref<Exam | null>(null)
const participants = ref<Participant[]>([])
const loading = ref(true)
const busy = ref(false)
const replaceOnImport = ref(false)
const error = ref<string | null>(null)
const notice = ref<string | null>(null)

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    const [detail, list] = await Promise.all([
      fetchExam(examId.value),
      fetchParticipants(examId.value),
    ])
    exam.value = detail
    participants.value = list
  } catch (err) {
    error.value = err instanceof Error ? err.message : '加载失败'
  } finally {
    loading.value = false
  }
}

async function importFile(event: Event): Promise<void> {
  const input = event.target as HTMLInputElement
  const file = input.files?.[0]
  input.value = ''
  if (!file) return

  busy.value = true
  error.value = null
  notice.value = null
  try {
    const result = await importParticipantsFile(
      examId.value,
      file,
      replaceOnImport.value,
    )
    notice.value = `已导入 ${result.imported} 人，跳过重复 ${result.skipped} 人，当前共 ${result.total} 人`
    await load()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '导入失败'
  } finally {
    busy.value = false
  }
}

async function remove(participant: Participant): Promise<void> {
  if (!window.confirm(`移除考生「${participant.name}」？`)) return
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
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <div class="head">
      <h1 class="title">考生名单{{ exam ? ` · ${exam.title}` : '' }}</h1>
      <RouterLink class="button" :to="areaPath('admin', `/exams/${examId}`)">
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
        <label class="button button--primary">
          <input
            class="hidden"
            type="file"
            accept=".csv,.xlsx"
            :disabled="busy"
            @change="importFile"
          />
          导入名单
        </label>
      </div>
    </section>

    <p v-if="error" class="hint hint--error">{{ error }}</p>
    <p v-else-if="notice" class="hint hint--ok">{{ notice }}</p>
    <p v-if="loading" class="hint">加载中…</p>
    <p v-else-if="!participants.length" class="hint">还没有考生名单。</p>

    <table v-else class="table">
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

    <p v-if="!loading && participants.length" class="total">
      共 {{ participants.length }} 人
    </p>
  </ContentPage>
</template>

<style scoped>
.head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 1rem;
  margin-bottom: 1.25rem;
}

.title {
  margin: 0;
  font-size: 1.5rem;
  font-weight: 600;
}

.block {
  margin-bottom: 1.5rem;
}

.hint {
  margin: 0 0 0.75rem;
  font-size: 0.8125rem;
  line-height: 1.8;
  color: var(--color-text-muted);
}

.hint--error {
  color: #f7768e;
}

.hint--ok {
  color: #9ece6a;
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
  border-bottom: 1px solid var(--color-border);
  font-weight: 500;
  text-align: left;
  color: var(--color-text-muted);
}

.table td {
  padding: 0.6rem 0.5rem;
  border-bottom: 1px solid rgba(255, 255, 255, 0.06);
}

.mono {
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
}

.badge {
  padding: 0.05rem 0.45rem;
  border: 1px solid var(--color-border);
  border-radius: 999px;
  font-size: 0.6875rem;
  color: var(--color-text-muted);
}

.badge--on {
  border-color: rgba(122, 162, 247, 0.6);
  color: var(--color-accent);
}

.button {
  padding: 0.4rem 0.95rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: transparent;
  font-size: 0.8125rem;
  cursor: pointer;
}

.button--primary {
  border-color: var(--color-accent);
  color: var(--color-accent);
}

.link {
  padding: 0;
  border: none;
  background: none;
  font-size: 0.8125rem;
  color: var(--color-accent);
  cursor: pointer;
}

.link:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

.link--danger {
  color: #f7768e;
}

.hidden {
  display: none;
}

.total {
  margin-top: 1rem;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}
</style>
