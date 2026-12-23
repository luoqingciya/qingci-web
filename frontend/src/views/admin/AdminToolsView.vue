<script setup lang="ts">
import SelectField from '../../components/SelectField.vue'
import FileUploader from '../../components/FileUploader.vue'
import { onMounted, reactive, ref } from 'vue'

import {
  createCronJob,
  createPaste,
  createShortLink,
  deleteCronJob,
  deleteFileDrop,
  deletePaste,
  deleteShortLink,
  fetchCronJobs,
  fetchCronLogs,
  fetchFileDrops,
  fetchPastes,
  fetchShortLinks,
  runCronJobNow,
  uploadFileDrop,
  type CronJob,
  type CronLog,
  type FileDropMeta,
  type PasteMeta,
  type ShortLink,
} from '../../api/platform'
import AdminNav from '../../components/AdminNav.vue'
import ContentPage from '../../components/ContentPage.vue'
import { useDialog } from '../../composables/useDialog'
import { useRoute, useRouter } from 'vue-router'
import { computed } from 'vue'
import { useToast } from '../../composables/useToast'
import { formatDateTime } from '../../utils/format'

const toast = useToast()
const dialog = useDialog()
const route = useRoute()
const router = useRouter()
const tab = computed({
  get: () => ['drops', 'pastes', 'cron'].includes(String(route.query.tab)) ? String(route.query.tab) : 'links',
  set: value => { void router.replace({ query: { tab: value } }) },
})

const submitting = ref(false)
const uploadKey = ref(0)
const loading = ref(true)
const loadFailures = ref<string[]>([])

async function submit(action: () => Promise<void>) {
  if (submitting.value) return
  submitting.value = true
  try { await action() } finally { submitting.value = false }
}

const links = ref<ShortLink[]>([])
const pastes = ref<PasteMeta[]>([])
const drops = ref<FileDropMeta[]>([])
const jobs = ref<CronJob[]>([])
const jobLogs = ref<CronLog[]>([])
const logsDialogRef = ref<HTMLDialogElement | null>(null)
const logsJobName = ref('')

const linkForm = reactive({ code: '', target_url: '', title: '', max_clicks: null as number | null })
const pasteForm = reactive({ title: '', language: 'text', content: '', password: '', burn_after_read: false, expire_hours: 24 })
const dropForm = reactive({ file: null as File | null, password: '', expire_hours: 168, max_downloads: null as number | null, remark: '' })
const cronForm = reactive({ name: '', url: '', method: 'GET', schedule_type: 'interval' as 'interval' | 'daily', interval_minutes: 60, daily_hour: 8, daily_minute: 0, expected_status: 200 })

function fmtBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / 1024 / 1024).toFixed(2)} MB`
}

async function copyUrl(path: string): Promise<void> {
  const full = `${window.location.origin}${path}`
  try {
    await navigator.clipboard.writeText(full)
    toast.success('链接已复制')
  } catch {
    toast.error(full)
  }
}

async function loadAll(): Promise<void> {
  loading.value = true
  const result = await Promise.allSettled([fetchShortLinks(), fetchPastes(), fetchFileDrops(), fetchCronJobs()])
  const [l, p, d, c] = result
  if (l.status === 'fulfilled') links.value = l.value
  if (p.status === 'fulfilled') pastes.value = p.value
  if (d.status === 'fulfilled') drops.value = d.value
  if (c.status === 'fulfilled') jobs.value = c.value
  loadFailures.value = ['links','pastes','drops','cron'].filter((_,i) => result[i].status === 'rejected')
  loading.value = false
}

async function addLink(): Promise<void> {
  try {
    await createShortLink({
      code: linkForm.code.trim() || undefined,
      target_url: linkForm.target_url.trim(),
      title: linkForm.title.trim(),
      max_clicks: linkForm.max_clicks || null,
    })
    Object.assign(linkForm, { code: '', target_url: '', title: '', max_clicks: null })
    toast.success('短链接已创建')
    links.value = await fetchShortLinks()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '创建失败')
  }
}

async function removeLink(id: number): Promise<void> {
  if (!await dialog.confirm({ title: '删除短链 #' + id + '？', message: '删除后无法撤销。', confirmText: '删除', tone: 'danger' })) return
  try {
    await deleteShortLink(id)
    links.value = await fetchShortLinks()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '删除失败')
  }
}

async function addPaste(): Promise<void> {
  try {
    const res = await createPaste({
      title: pasteForm.title,
      language: pasteForm.language,
      content: pasteForm.content,
      password: pasteForm.password || undefined,
      burn_after_read: pasteForm.burn_after_read,
      expire_hours: pasteForm.expire_hours || null,
    })
    Object.assign(pasteForm, { title: '', content: '', password: '', burn_after_read: false })
    toast.success(`已加密保存：${res.share_path}`)
    pastes.value = await fetchPastes()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '保存失败')
  }
}

async function removePaste(id: number): Promise<void> {
  if (!await dialog.confirm({ title: '删除剪贴板内容 #' + id + '？', message: '删除后无法撤销。', confirmText: '删除', tone: 'danger' })) return
  try {
    await deletePaste(id)
    pastes.value = await fetchPastes()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '删除失败')
  }
}


async function addDrop(): Promise<void> {
  if (!dropForm.file) {
    toast.error('请选择文件')
    return
  }
  try {
    const res = await uploadFileDrop({
      file: dropForm.file,
      password: dropForm.password || undefined,
      expire_hours: dropForm.expire_hours,
      max_downloads: dropForm.max_downloads,
      remark: dropForm.remark,
    })
    uploadKey.value++
    Object.assign(dropForm, { file: null, password: '', remark: '', max_downloads: null })
    toast.success(`上传成功：${res.share_path}`)
    drops.value = await fetchFileDrops()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '上传失败')
  }
}

async function removeDrop(id: number): Promise<void> {
  if (!await dialog.confirm({ title: '删除中转文件 #' + id + '？', message: '删除后无法撤销。', confirmText: '删除', tone: 'danger' })) return
  try {
    await deleteFileDrop(id)
    drops.value = await fetchFileDrops()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '删除失败')
  }
}

async function addCron(): Promise<void> {
  try {
    await createCronJob({ ...cronForm })
    Object.assign(cronForm, { name: '', url: '' })
    toast.success('定时任务已创建')
    jobs.value = await fetchCronJobs()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '创建失败')
  }
}

async function runJob(job: CronJob): Promise<void> {
  try {
    const res = await runCronJobNow(job.id)
    if (res.success) toast.success(`执行成功：HTTP ${res.http_code}（${res.duration_ms}ms）`)
    else toast.error(res.error_message || '执行失败')
    jobs.value = await fetchCronJobs()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '执行失败')
  }
}

async function openLogs(job: CronJob): Promise<void> {
  logsJobName.value = job.name
  jobLogs.value = await fetchCronLogs(job.id)
  logsDialogRef.value?.showModal()
}

async function removeCron(id: number): Promise<void> {
  if (!await dialog.confirm({ title: '删除定时任务 #' + id + '？', message: '删除后无法撤销。', confirmText: '删除', tone: 'danger' })) return
  try {
    await deleteCronJob(id)
    jobs.value = await fetchCronJobs()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '删除失败')
  }
}

onMounted(loadAll)
</script>

<template>
  <ContentPage area="admin" title="个人工具箱">
    <AdminNav />
    <div class="tools-page">
      <header class="page-head">
        <h1 class="page-title">个人工具箱</h1>
        <p class="muted">创建短链接、分享临时内容或管理定时任务。</p>
      </header>

      <div class="tabs" role="group" aria-label="工具类型">
        <button class="tab" :aria-pressed="tab === 'links'" type="button" @click="tab = 'links'">短链接 ({{ links.length }})</button>
        <button class="tab" :aria-pressed="tab === 'pastes'" type="button" @click="tab = 'pastes'">加密剪贴板 ({{ pastes.length }})</button>
        <button class="tab" :aria-pressed="tab === 'drops'" type="button" @click="tab = 'drops'">文件中转 ({{ drops.length }})</button>
        <button class="tab" :aria-pressed="tab === 'cron'" type="button" @click="tab = 'cron'">定时任务 ({{ jobs.length }})</button>
      </div>

      <p v-if="loading" role="status" class="muted">正在加载记录…</p>
      <p v-else-if="loadFailures.includes(tab)" role="alert">记录加载失败，<button class="link" type="button" @click="loadAll">重试</button></p>
      <!-- 短链接 -->
      <section v-show="tab === 'links'" class="tool-section">
        <form class="tool-form" @submit.prevent="submit(addLink)" :aria-busy="submitting">
          <label class="wide">目标地址（必填）<input v-model="linkForm.target_url" class="input" type="url" required placeholder="https://example.com" /></label>
          <label>自定义短码<input v-model="linkForm.code" class="input" placeholder="留空自动生成" /></label>
          <label>备注标题<input v-model="linkForm.title" class="input" placeholder="选填" /></label>
          <button class="button button--primary" type="submit" :disabled="submitting">{{ submitting ? '创建中…' : '创建短链' }}</button>
        </form>
        <table v-if="links.length" class="data-table manage-list">
          <thead><tr><th>短链</th><th>目标地址</th><th>点击</th><th>操作</th></tr></thead>
          <tbody>
            <tr v-for="l in links" :key="l.id">
              <td data-label="短链"><a :href="l.short_path" target="_blank">{{ l.short_path }}</a></td>
              <td data-label="目标地址" class="break-all muted">{{ l.target_url }}</td>
              <td data-label="点击">{{ l.clicks }}{{ l.max_clicks ? ` / ${l.max_clicks}` : '' }}</td>
              <td data-label="操作" class="actions-cell">
                <button class="link-btn" type="button" @click="copyUrl(l.short_path)">复制</button>
                <button class="link-btn link-btn--danger" type="button" @click="removeLink(l.id)">删除</button>
              </td>
            </tr>
          </tbody>
        </table>
      </section>

      <!-- 加密剪贴板 -->
      <section v-show="tab === 'pastes'" class="tool-section">
        <form class="tool-form" @submit.prevent="submit(addPaste)" :aria-busy="submitting">
          <label>标题<input v-model="pasteForm.title" class="input" placeholder="选填" /></label>
          <label>内容语言<input v-model="pasteForm.language" class="input" placeholder="text / json / sh" /></label>
          <label>访问密码<input v-model="pasteForm.password" type="password" class="input" autocomplete="new-password" placeholder="选填" /></label>
          <label>有效期（小时，0 为永久）<input v-model.number="pasteForm.expire_hours" class="input" type="number" min="0" required /></label>
          <label class="wide">分享内容（必填）<textarea v-model="pasteForm.content" class="input" rows="5" required placeholder="输入文本或代码" /></label>
          <label class="check"><input v-model="pasteForm.burn_after_read" type="checkbox" /> 阅后即焚</label>
          <button class="button button--primary" type="submit" :disabled="submitting">{{ submitting ? '加密中…' : '加密生成分享链接' }}</button>
        </form>
        <table v-if="pastes.length" class="data-table manage-list">
          <thead><tr><th>分享链接</th><th>标题</th><th>保护</th><th>查看</th><th>操作</th></tr></thead>
          <tbody>
            <tr v-for="p in pastes" :key="p.id">
              <td data-label="分享链接"><a :href="p.share_path" target="_blank">{{ p.share_path }}</a></td>
              <td data-label="标题">{{ p.title || '未命名' }}</td>
              <td data-label="保护">{{ p.has_password ? '密码' : '无' }}{{ p.burn_after_read ? ' · 阅后即焚' : '' }}</td>
              <td data-label="查看">{{ p.views }}</td>
              <td data-label="操作" class="actions-cell">
                <button class="link-btn" type="button" @click="copyUrl(p.share_path)">复制</button>
                <button class="link-btn link-btn--danger" type="button" @click="removePaste(p.id)">销毁</button>
              </td>
            </tr>
          </tbody>
        </table>
      </section>

      <!-- 文件中转站 -->
      <section v-show="tab === 'drops'" class="tool-section">
        <form class="tool-form" @submit.prevent="submit(addDrop)" :aria-busy="submitting">
          <FileUploader :key="uploadKey" class="wide" :disabled="submitting" @select="dropForm.file = $event[0]" />
          <label>提取码<input v-model="dropForm.password" class="input" type="password" autocomplete="new-password" placeholder="选填" /></label>
          <label>下载次数上限<input v-model.number="dropForm.max_downloads" class="input" type="number" min="1" placeholder="不限制" /></label>
          <label>有效期（小时）<input v-model.number="dropForm.expire_hours" class="input" type="number" min="0" required /></label>
          <button class="button button--primary" type="submit" :disabled="submitting || !dropForm.file">{{ submitting ? '上传中…' : '上传分享' }}</button>
        </form>
        <table v-if="drops.length" class="data-table manage-list">
          <thead><tr><th>提取页</th><th>文件名</th><th>大小</th><th>下载</th><th>操作</th></tr></thead>
          <tbody>
            <tr v-for="d in drops" :key="d.id">
              <td data-label="提取页"><a :href="d.share_path" target="_blank">{{ d.share_path }}</a></td>
              <td data-label="文件名">{{ d.filename }}</td>
              <td data-label="大小">{{ fmtBytes(d.size_bytes) }}</td>
              <td data-label="下载">{{ d.downloads }}{{ d.max_downloads ? ` / ${d.max_downloads}` : '' }}</td>
              <td data-label="操作" class="actions-cell">
                <button class="link-btn" type="button" @click="copyUrl(d.share_path)">复制</button>
                <button class="link-btn link-btn--danger" type="button" @click="removeDrop(d.id)">删除</button>
              </td>
            </tr>
          </tbody>
        </table>
      </section>

      <!-- 定时任务 -->
      <section v-show="tab === 'cron'" class="tool-section">
        <form class="tool-form" @submit.prevent="submit(addCron)" :aria-busy="submitting">
          <label class="wide">请求地址（必填）<input v-model="cronForm.url" class="input" type="url" required placeholder="https://example.com/health" /></label>
          <label>任务名称（必填）<input v-model="cronForm.name" class="input" required placeholder="例如，服务检查" /></label>
          <div>请求方法<SelectField v-model="cronForm.method" aria-label="请求方法" :options="['GET','POST','HEAD'].map(value => ({value,label:value}))" /></div>
          <label>执行间隔（分钟）<input v-model.number="cronForm.interval_minutes" class="input" type="number" min="1" required /></label>
          <button class="button button--primary" type="submit" :disabled="submitting">{{ submitting ? '添加中…' : '添加任务' }}</button>
        </form>
        <table v-if="jobs.length" class="data-table manage-list">
          <thead><tr><th>名称 / URL</th><th>周期</th><th>最近状态</th><th>操作</th></tr></thead>
          <tbody>
            <tr v-for="j in jobs" :key="j.id">
              <td data-label="名称 / URL"><div>{{ j.name }}</div><div class="muted">{{ j.method }} {{ j.url }}</div></td>
              <td data-label="周期">{{ j.schedule_type === 'daily' ? `每日 ${j.daily_hour}:${String(j.daily_minute).padStart(2, '0')}` : `每 ${j.interval_minutes} 分钟` }}</td>
              <td data-label="最近状态">{{ j.last_status }}{{ j.last_http_code ? ` (${j.last_http_code})` : '' }}{{ j.last_duration_ms ? ` · ${j.last_duration_ms}ms` : '' }}</td>
              <td data-label="操作" class="actions-cell">
                <button class="link-btn" type="button" @click="runJob(j)">立即执行</button>
                <button class="link-btn" type="button" @click="openLogs(j)">日志</button>
                <button class="link-btn link-btn--danger" type="button" @click="removeCron(j.id)">删除</button>
              </td>
            </tr>
          </tbody>
        </table>
      </section>
    </div>

    <dialog ref="logsDialogRef" class="modal modal--wide">
      <div class="modal__form">
        <div class="form-foot">
          <h2 class="modal__title">执行日志：{{ logsJobName }}</h2>
          <button class="button button--sm" type="button" @click="logsDialogRef?.close()">关闭</button>
        </div>
        <p v-if="!jobLogs.length" class="muted">暂无执行日志。</p>
        <ul v-else class="log-list">
          <li v-for="lg in jobLogs" :key="lg.id">
            <strong>{{ lg.success ? '成功' : '失败' }}</strong> · HTTP {{ lg.http_code ?? 'ERR' }} · {{ lg.duration_ms }}ms · {{ formatDateTime(lg.created_at) }}
            <div v-if="lg.error_message" class="err-line">{{ lg.error_message }}</div>
          </li>
        </ul>
      </div>
    </dialog>
  </ContentPage>
</template>

<style scoped>
.tools-page { display: flex; flex-direction: column; gap: 1.15rem; }
.page-title { margin: 0; font-size: 1.5rem; font-weight: 600; }
.muted { color: var(--color-text-muted); font-size: var(--text-xs); margin: 0.25rem 0 0; }
.tabs { display: flex; flex-wrap: wrap; gap: 0.45rem; }
.tab { padding: 0.45rem 0.9rem; border: 1px solid var(--color-border); border-radius: var(--radius-pill); background: var(--color-surface); color: var(--color-text-muted); font-size: var(--text-sm); cursor: pointer; }
.tab[aria-pressed=true] { border-color: var(--color-accent-border); background: var(--color-accent-soft); color: var(--color-accent); }
.tool-section { min-width:0; border-top:1px solid var(--color-border-soft); }
.tool-form {
  display:grid; grid-template-columns:repeat(auto-fit,minmax(min(100%,12rem),1fr));
  gap:1rem; align-items:end; padding:1.3rem 0; color:var(--color-text-secondary); font-size:var(--text-sm);
}
.tool-form > :is(label,div):not(.check,.uploader) { display:grid; gap:.45rem; min-width:0; }
.tool-form .wide { grid-column:1/-1; }
.tool-form .check { display:flex; align-items:center; gap:.5rem; min-height:2.65rem; }
.tool-form .button { justify-self:start; min-height:2.65rem; }
.tool-form .input { min-width:0; }
@media(max-width:60rem) { .tab { min-height:44px; } }
@media(max-width:32rem) {
  .tabs { display:grid; grid-template-columns:repeat(2,minmax(0,1fr)); }
  .tab { padding:.45rem .25rem; }
  .tool-form .button { width:100%; }
}
.data-table { width: 100%; border-collapse: collapse; font-size: var(--text-sm); }
.data-table th, .data-table td { padding: 0.65rem 0.5rem; border-bottom: 1px solid var(--color-border-soft); text-align: left; }
.break-all { overflow-wrap:anywhere; }
.actions-cell { display: flex; gap: 0.6rem; white-space: nowrap; }
.link-btn { background: none; border: none; padding: 0; color: var(--color-accent); font-size: var(--text-xs); cursor: pointer; }
.link-btn--danger { color: var(--color-danger); }
.modal { width: min(640px, calc(100vw - 2rem)); padding: 0; border: 1px solid var(--color-border); border-radius: 14px; background: var(--color-surface-modal); color: var(--color-text); }
.modal::backdrop { background: var(--color-overlay); }
.modal__form { display: flex; flex-direction: column; gap: 0.8rem; padding: 1.25rem; }
.modal__title { margin: 0; font-size: 1.1rem; }
.log-list { list-style: none; margin: 0; padding: 0; max-height: 22rem; overflow-y: auto; font-size: var(--text-xs); }
.log-list li { padding: 0.5rem 0; border-bottom: 1px solid var(--color-border-soft); }
.err-line { color: var(--color-danger); margin-top: 0.2rem; }
</style>
