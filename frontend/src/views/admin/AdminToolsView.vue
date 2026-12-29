<script setup lang="ts">
import ToolScene from '../../components/ToolScene.vue'
import PageState from '../../components/PageState.vue'
import ShareLink from '../../components/ShareLink.vue'
import AdminTabBar from '../../components/AdminTabBar.vue'
import SelectField from '../../components/SelectField.vue'
import FileUploader from '../../components/FileUploader.vue'
import { Box, Link2, ClipboardList, PackageOpen, Timer } from '@lucide/vue'
import { publicUrl } from '../../utils/nav'
import { useSiteStore } from '../../stores/site'
import { computed, onMounted, reactive, ref } from 'vue'

import {
  createCronJob,
  createPaste,
  createShortLink,
  deleteCronJob,
  deleteFileDrop,
  deletePaste,
  deleteShortLink,
  fetchCronJobs,
  fetchFileDrops,
  fetchPastes,
  fetchShortLinks,
  runCronJobNow,
  uploadFileDrop,
  type CronJob,
  type FileDropMeta,
  type PasteMeta,
  type ShortLink,
} from '../../api/platform'
import { cadence, jobState, verifyRetry } from '../../components/ops/plan'
import { useCronLogs } from '../../components/ops/useCronLogs'
import { useVisiblePolling } from '../../composables/useVisiblePolling'
import ContentPage from '../../components/ContentPage.vue'
import { useDialog } from '../../composables/useDialog'
import { useRoute, useRouter } from 'vue-router'
import { useToast } from '../../composables/useToast'
import { formatDateTime } from '../../utils/format'

const toast = useToast()
const site = useSiteStore()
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
const logsDialogRef = ref<HTMLDialogElement | null>(null)
const logsId = ref<number>()
const logsJob = computed(() => jobs.value.find(job => job.id === logsId.value))
const { logs: jobLogs, error: logsError, loading: logsBusy, reload: reloadLogs } = useCronLogs(() => logsJob.value)
const pendingJobs = reactive(new Set<number>())
const confirmingJob = ref<number>()
const cronError = ref('')
const cronRows = computed(() => jobs.value.map(job => ({
  job, state: jobState(job, pendingJobs.has(job.id)),
})))
const { pending: cronLoading, refresh: refreshJobs, restart: reloadJobs, lifetime } = useVisiblePolling(
  computed(() => tab.value === 'cron'), 15000, async signal => {
    try {
      const result = await fetchCronJobs(signal)
      if (signal.aborted) return
      jobs.value = result
      cronError.value = ''
    } catch (err) {
      if (!signal.aborted) cronError.value = err instanceof Error ? err.message : '定时任务加载失败'
    }
  },
)

const linkForm = reactive({ code: '', target_url: '', title: '', max_clicks: null as number | null })
const pasteForm = reactive({ title: '', language: 'text', content: '', password: '', burn_after_read: false, expire_hours: 24 })
const dropForm = reactive({ file: null as File | null, password: '', expire_hours: 168, max_downloads: null as number | null, remark: '' })
const cronForm = reactive({ name: '', url: '', method: 'GET', schedule_type: 'interval' as 'interval' | 'daily', interval_minutes: 60, daily_hour: 8, daily_minute: 0, expected_status: 200 })

function fmtBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / 1024 / 1024).toFixed(2)} MB`
}

async function loadAll(): Promise<void> {
  loading.value = true
  const result = await Promise.allSettled([fetchShortLinks(), fetchPastes(), fetchFileDrops()])
  if (lifetime.aborted) return
  const [l, p, d] = result
  if (l.status === 'fulfilled') links.value = l.value
  if (p.status === 'fulfilled') pastes.value = p.value
  if (d.status === 'fulfilled') drops.value = d.value
  loadFailures.value = ['links','pastes','drops'].filter((_,i) => result[i].status === 'rejected')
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
    await createPaste({
      title: pasteForm.title,
      language: pasteForm.language,
      content: pasteForm.content,
      password: pasteForm.password || undefined,
      burn_after_read: pasteForm.burn_after_read,
      expire_hours: pasteForm.expire_hours || null,
    })
    Object.assign(pasteForm, { title: '', content: '', password: '', burn_after_read: false })
    toast.success('已加密保存，可在列表中复制分享链接')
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
    await uploadFileDrop({
      file: dropForm.file,
      password: dropForm.password || undefined,
      expire_hours: dropForm.expire_hours,
      max_downloads: dropForm.max_downloads,
      remark: dropForm.remark,
    })
    uploadKey.value++
    Object.assign(dropForm, { file: null, password: '', remark: '', max_downloads: null })
    toast.success('上传成功，可在列表中复制提取链接')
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
    reloadJobs()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '创建失败')
  }
}

async function runJob(job: CronJob): Promise<void> {
  if (job.running || pendingJobs.has(job.id) || confirmingJob.value !== undefined || cronLoading.value) return
  if (jobState(job).uncertain) {
    confirmingJob.value = job.id
    const ok = await dialog.confirm({
      title: '重试「' + job.name + '」', message: verifyRetry, confirmText: '确认重试', tone: 'warn',
    })
    if (lifetime.aborted) return
    confirmingJob.value = undefined
    if (!ok) return
    const current = jobs.value.find(item => item.id === job.id)
    if (!current || !jobState(current).uncertain || current.last_run_at !== job.last_run_at) {
      toast.error('任务状态已变化，请核对后再执行')
      return
    }
  }
  pendingJobs.add(job.id)
  try {
    const res = await runCronJobNow(job.id)
    if (lifetime.aborted) return
    if (res.success) toast.success(`执行成功：HTTP ${res.http_code}（${res.duration_ms}ms）`)
    else toast.error(res.error_message || '执行失败')
  } catch (err) {
    if (!lifetime.aborted) toast.error(err instanceof Error ? err.message : '请求未完成，请核对运行记录')
  } finally {
    if (!lifetime.aborted) {
      pendingJobs.delete(job.id)
      reloadJobs()
    }
  }
}

function openLogs(job: CronJob) {
  logsId.value = job.id
  logsDialogRef.value?.showModal()
}

async function removeCron(id: number): Promise<void> {
  if (!await dialog.confirm({ title: '删除定时任务 #' + id + '？', message: '删除后无法撤销。', confirmText: '删除', tone: 'danger' })) return
  if (lifetime.aborted || pendingJobs.has(id) || jobs.value.find(job => job.id === id)?.running) return
  try {
    await deleteCronJob(id)
    reloadJobs()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '删除失败')
  }
}

onMounted(() => {
  void loadAll()
  // 其他标签页只获取一次任务总数，打开定时任务后再持续更新。
  if (tab.value !== 'cron') refreshJobs()
})
</script>

<template>
  <ContentPage area="admin" title="个人工具箱">
    <div class="tools-page">
      <header class="page-head">
        <div>
          <h1 class="page-title">个人工具箱</h1>
          <p class="muted">创建短链接、分享临时内容或管理定时任务。</p>
        </div>
        <a v-if="site.modulesReady && site.modules.enable_tools" class="button button--sm" :href="publicUrl('/cube')" target="_blank" rel="noopener noreferrer">
          <Box :size="16" aria-hidden="true" />魔方复原
        </a>
      </header>

      <AdminTabBar role="group" aria-label="工具类型">
        <button class="form-tab" :aria-pressed="tab === 'links'" type="button" @click="tab = 'links'"><Link2 :size="16" aria-hidden="true" />短链接<span>{{ links.length }}</span></button>
        <button class="form-tab" :aria-pressed="tab === 'pastes'" type="button" @click="tab = 'pastes'"><ClipboardList :size="16" aria-hidden="true" />加密剪贴板<span>{{ pastes.length }}</span></button>
        <button class="form-tab" :aria-pressed="tab === 'drops'" type="button" @click="tab = 'drops'"><PackageOpen :size="16" aria-hidden="true" />文件中转<span>{{ drops.length }}</span></button>
        <button class="form-tab" :aria-pressed="tab === 'cron'" type="button" @click="tab = 'cron'"><Timer :size="16" aria-hidden="true" />定时任务<span>{{ jobs.length }}</span></button>
      </AdminTabBar>

      <PageState v-if="tab !== 'cron' && loading" kind="loading" title="正在加载记录" />
      <p v-else-if="loadFailures.includes(tab)" role="alert">记录加载失败，<button class="link" type="button" @click="loadAll">重试</button></p>
      <!-- 短链接 -->
      <section v-show="tab === 'links'" class="tool-section">
        <form class="tool-form" @submit.prevent="submit(addLink)" :aria-busy="submitting">
          <header class="tool-intro">
            <ToolScene scene="links" />
            <h2>新建短链接</h2>
            <p dir="ltr">{{ publicUrl('/go/') }}{{ linkForm.code.trim() || '…' }}</p>
          </header>
          <div class="tool-fields">
            <label class="wide">目标地址（必填）<input v-model="linkForm.target_url" class="input" type="url" required placeholder="https://example.com" /></label>
            <label>自定义短码<input v-model="linkForm.code" class="input" placeholder="留空自动生成" /></label>
            <label>备注标题<input v-model="linkForm.title" class="input" placeholder="选填" /></label>
            <button class="button button--primary" type="submit" :disabled="submitting">{{ submitting ? '创建中…' : '创建短链' }}</button>
          </div>
        </form>
        <table v-if="links.length" class="data-table manage-list">
          <thead><tr><th>短链</th><th>目标地址</th><th>点击</th><th>操作</th></tr></thead>
          <tbody>
            <tr v-for="l in links" :key="l.id">
              <td data-label="短链" class="tool-link">
                <ShareLink :url="publicUrl(l.short_path)" :display="l.short_path" :label="`短链 · ${l.title || l.code}`" />
              </td>
              <td data-label="目标地址" class="break-all muted">{{ l.target_url }}</td>
              <td data-label="点击">{{ l.clicks }}{{ l.max_clicks ? ` / ${l.max_clicks}` : '' }}</td>
              <td data-label="操作" class="actions-cell">
                <button class="link-btn link-btn--danger" type="button" @click="removeLink(l.id)">删除</button>
              </td>
            </tr>
          </tbody>
        </table>
        <p v-else-if="!loading && !loadFailures.includes('links')" class="tool-empty">
          <Link2 :size="18" aria-hidden="true" />创建后可在这里复制短链接、查看点击次数。
        </p>
      </section>

      <!-- 加密剪贴板 -->
      <section v-show="tab === 'pastes'" class="tool-section">
        <form class="tool-form" @submit.prevent="submit(addPaste)" :aria-busy="submitting">
          <header class="tool-intro">
            <ToolScene scene="pastes" />
            <h2>加密分享</h2>
            <p>{{ pasteForm.content.length }} 字符 · {{ pasteForm.burn_after_read ? '阅后即焚' : '可重复查看' }}</p>
            <small>{{ pasteForm.password ? '密码保护' : '未设密码' }} · {{ pasteForm.expire_hours === 0 ? '永久有效' : pasteForm.expire_hours + ' 小时' }}</small>
          </header>
          <div class="tool-fields">
            <label>标题<input v-model="pasteForm.title" class="input" placeholder="选填" /></label>
            <label>内容语言<input v-model="pasteForm.language" class="input" placeholder="text / json / sh" /></label>
            <label>访问密码<input v-model="pasteForm.password" type="password" class="input" autocomplete="new-password" placeholder="选填" /></label>
            <label>有效期（小时，0 为永久）<input v-model.number="pasteForm.expire_hours" class="input" type="number" min="0" required /></label>
            <label class="wide">分享内容（必填）<textarea v-model="pasteForm.content" class="input" rows="5" required placeholder="输入文本或代码" /></label>
            <label class="check"><input v-model="pasteForm.burn_after_read" type="checkbox" class="admin-switch" role="switch" /> 阅后即焚</label>
            <button class="button button--primary" type="submit" :disabled="submitting">{{ submitting ? '加密中…' : '加密生成分享链接' }}</button>
          </div>
        </form>
        <table v-if="pastes.length" class="data-table manage-list">
          <thead><tr><th>分享链接</th><th>标题</th><th>保护</th><th>查看</th><th>操作</th></tr></thead>
          <tbody>
            <tr v-for="p in pastes" :key="p.id">
              <td data-label="分享链接" class="tool-link">
                <ShareLink :url="publicUrl(p.share_path)" :display="p.share_path" :label="`分享链接 · ${p.title || '未命名'}`" />
              </td>
              <td data-label="标题">{{ p.title || '未命名' }}</td>
              <td data-label="保护">{{ p.has_password ? '密码' : '无' }}{{ p.burn_after_read ? ' · 阅后即焚' : '' }}</td>
              <td data-label="查看">{{ p.views }}</td>
              <td data-label="操作" class="actions-cell">
                <button class="link-btn link-btn--danger" type="button" @click="removePaste(p.id)">销毁</button>
              </td>
            </tr>
          </tbody>
        </table>
        <p v-else-if="!loading && !loadFailures.includes('pastes')" class="tool-empty">
          <ClipboardList :size="18" aria-hidden="true" />生成的分享链接和查看次数会显示在这里。
        </p>
      </section>

      <!-- 文件中转站 -->
      <section v-show="tab === 'drops'" class="tool-section">
        <form class="tool-form" @submit.prevent="submit(addDrop)" :aria-busy="submitting">
          <header class="tool-intro">
            <ToolScene scene="drops" />
            <h2>文件分享</h2>
            <p>{{ dropForm.file ? fmtBytes(dropForm.file.size) : '待选择文件' }} · {{ dropForm.max_downloads ? '限下载 ' + dropForm.max_downloads + ' 次' : '不限下载次数' }}</p>
          </header>
          <div class="tool-fields">
            <FileUploader :key="uploadKey" class="wide" :disabled="submitting" @select="dropForm.file = $event[0]" />
            <label>提取码<input v-model="dropForm.password" class="input" type="password" autocomplete="new-password" placeholder="选填" /></label>
            <label>下载次数上限<input v-model.number="dropForm.max_downloads" class="input" type="number" min="1" placeholder="不限制" /></label>
            <label>有效期（小时）<input v-model.number="dropForm.expire_hours" class="input" type="number" min="0" required /></label>
            <button class="button button--primary" type="submit" :disabled="submitting || !dropForm.file">{{ submitting ? '上传中…' : '上传分享' }}</button>
          </div>
        </form>
        <table v-if="drops.length" class="data-table manage-list">
          <thead><tr><th>提取页</th><th>文件名</th><th>大小</th><th>下载</th><th>操作</th></tr></thead>
          <tbody>
            <tr v-for="d in drops" :key="d.id">
              <td data-label="提取页" class="tool-link">
                <ShareLink :url="publicUrl(d.share_path)" :display="d.share_path" :label="`提取链接 · ${d.filename}`" />
              </td>
              <td data-label="文件名">{{ d.filename }}</td>
              <td data-label="大小">{{ fmtBytes(d.size_bytes) }}</td>
              <td data-label="下载">{{ d.downloads }}{{ d.max_downloads ? ` / ${d.max_downloads}` : '' }}</td>
              <td data-label="操作" class="actions-cell">
                <button class="link-btn link-btn--danger" type="button" @click="removeDrop(d.id)">删除</button>
              </td>
            </tr>
          </tbody>
        </table>
        <p v-else-if="!loading && !loadFailures.includes('drops')" class="tool-empty">
          <PackageOpen :size="18" aria-hidden="true" />上传后可在这里查看提取链接和下载次数。
        </p>
      </section>

      <!-- 定时任务 -->
      <section v-show="tab === 'cron'" class="tool-section">
        <form class="tool-form" @submit.prevent="submit(addCron)" :aria-busy="submitting">
          <header class="tool-intro">
            <ToolScene scene="cron" />
            <h2>新建定时任务</h2>
            <p>{{ cronForm.method }} · {{ cronForm.interval_minutes > 0 ? '每 ' + cronForm.interval_minutes + ' 分钟' : '请设置间隔' }}</p>
          </header>
          <div class="tool-fields">
            <label class="wide">请求地址（必填）<input v-model="cronForm.url" class="input" type="url" required placeholder="https://example.com/health" /></label>
            <label>任务名称（必填）<input v-model="cronForm.name" class="input" required placeholder="例如，服务检查" /></label>
            <div>请求方法<SelectField v-model="cronForm.method" aria-label="请求方法" :options="['GET','POST','HEAD'].map(value => ({value,label:value}))" /></div>
            <label>执行间隔（分钟）<input v-model.number="cronForm.interval_minutes" class="input" type="number" min="1" required /></label>
            <button class="button button--primary" type="submit" :disabled="submitting">{{ submitting ? '添加中…' : '添加任务' }}</button>
          </div>
        </form>
        <div class="form-foot">
          <span class="muted">每 15 秒更新任务状态</span>
          <button class="button button--sm" type="button" :disabled="cronLoading" @click="refreshJobs">{{ cronLoading ? '刷新中…' : '刷新' }}</button>
        </div>
        <p v-if="cronError" role="alert" class="err-line">{{ cronError }}</p>
        <table v-if="jobs.length" class="data-table manage-list">
          <thead><tr><th>名称 / URL</th><th>周期</th><th>最近状态</th><th>操作</th></tr></thead>
          <tbody>
            <tr v-for="{ job: j, state } in cronRows" :key="j.id">
              <td data-label="名称 / URL"><div>{{ j.name }}</div><div class="muted">{{ j.method }} {{ j.url }}</div></td>
              <td data-label="周期">{{ cadence(j) }}</td>
              <td data-label="最近状态">
                <span :class="{ 'err-line': state.success === false, uncertain: state.uncertain }">{{ state.label }}</span>
                <template v-if="state.success != null">{{ j.last_http_code ? ` (${j.last_http_code})` : '' }}{{ j.last_duration_ms != null ? ` · ${j.last_duration_ms}ms` : '' }}</template>
                <div v-if="state.at" class="muted">{{ formatDateTime(state.at) }}</div>
              </td>
              <td data-label="操作" class="actions-cell">
                <button class="link-btn" type="button" :disabled="state.running || confirmingJob !== undefined || cronLoading" @click="runJob(j)">{{ state.retry ? '重试' : '立即执行' }}</button>
                <button class="link-btn" type="button" @click="openLogs(j)">日志</button>
                <button class="link-btn link-btn--danger" type="button" :disabled="state.running || confirmingJob !== undefined" @click="removeCron(j.id)">删除</button>
              </td>
            </tr>
          </tbody>
        </table>
        <p v-else-if="!cronLoading && !cronError" class="tool-empty">
          <Timer :size="18" aria-hidden="true" />添加任务后可在这里查看运行结果和日志。
        </p>
      </section>
    </div>

    <dialog ref="logsDialogRef" class="modal modal--wide" aria-labelledby="job-log-title" @close="logsId = undefined">
      <div class="modal__form">
        <div class="form-foot">
          <h2 id="job-log-title" class="modal__title">执行日志：{{ logsJob?.name }}</h2>
          <button class="button button--sm" type="button" @click="logsDialogRef?.close()">关闭</button>
        </div>
        <p v-if="logsBusy" class="muted" role="status">正在读取日志…</p>
        <div v-else-if="logsError" class="form-foot">
          <span class="err-line" role="alert">{{ logsError }}</span>
          <button v-if="logsJob" class="button button--sm" type="button" @click="reloadLogs">重新读取</button>
        </div>
        <p v-else-if="!jobLogs.length" class="muted">暂无执行日志。</p>
        <ul v-else class="log-list">
          <li v-for="lg in jobLogs" :key="lg.id">
            <strong>{{ lg.success ? '成功' : '失败' }}</strong> · {{ lg.trigger === 'manual' ? '手动' : '定时' }} · HTTP {{ lg.http_code ?? 'ERR' }} · {{ lg.duration_ms }}ms · {{ formatDateTime(lg.created_at) }}
            <div v-if="lg.error_message" class="err-line">{{ lg.error_message }}</div>
          </li>
        </ul>
      </div>
    </dialog>
  </ContentPage>
</template>

<style scoped>
.tools-page { display: flex; flex-direction: column; gap: 1.15rem; }
.tools-page .page-head { display:flex; align-items:center; justify-content:space-between; gap:.75rem; flex-wrap:wrap; }
.page-title { margin: 0; font-size: 1.5rem; font-weight: 600; }
.muted { color: var(--color-text-muted); font-size: var(--text-xs); margin: 0.25rem 0 0; }
.tools-page .form-tabs { margin:0; }
.form-tab span {
  min-width:1.45rem; padding:.05rem .35rem; border-radius:var(--radius-pill);
  background:var(--color-hover); font-size:var(--text-xs); font-variant-numeric:tabular-nums;
}
.tool-section { min-width:0; container-type:inline-size; }
.form-foot { display:flex; flex-wrap:wrap; align-items:center; justify-content:space-between; gap:.75rem; }
.tool-section > .form-foot { margin-bottom:.75rem; font-size:var(--text-xs); }
.tool-form {
  display:grid; grid-template-columns:minmax(0,27%) minmax(0,1fr);
  background:var(--color-surface); border:1px solid var(--color-border-soft);
  border-radius:var(--radius-lg); margin-bottom:1.5rem;
  color:var(--color-text-secondary); font-size:var(--text-sm);
}
.tool-intro {
  position:relative; isolation:isolate; overflow:hidden; display:grid; justify-items:center;
  align-content:center; text-align:center; gap:.5rem; padding:1.5rem;
  border-radius:inherit; border-start-end-radius:0; border-end-end-radius:0;
  border-right:1px solid var(--color-border-soft); color:var(--color-accent);
  background:radial-gradient(ellipse at 50% 38%,#34313a,#191e2d 54%,#111521);
}
.tool-intro small { font-size:var(--text-xs); color:var(--color-text-muted); }
.tool-empty {
  display:flex; align-items:center; justify-content:center; gap:.65rem; color:var(--color-text-muted);
  font-size:var(--text-xs); line-height:1.65; margin:0; padding:1.5rem .4rem;
  border-top:1px solid var(--color-border-soft);
}
.tool-empty svg { flex:none; }
.tool-intro h2 { margin:.5rem 0 0; color:var(--color-text); font-size:1.18rem; }
.tool-intro p { margin:0; font-size:var(--text-xs); overflow-wrap:anywhere; max-width:100%; }
.tool-fields {
  display:grid; grid-template-columns:repeat(2,minmax(0,1fr)); gap:1rem 1.25rem;
  align-items:end; padding:clamp(1.1rem, 3cqi, 2rem);
}
.tool-fields > :is(label,div):not(.check,.uploader) { display:grid; gap:.45rem; min-width:0; }
.tool-fields .wide { grid-column:1/-1; }
.tool-fields .check { display:flex; align-items:center; gap:.6rem; min-height:44px; cursor:pointer; }
.tool-fields .button { grid-column:-2/-1; justify-self:end; min-height:44px; min-width:8rem; }
.tool-fields .input { min-width:0; }
@container(max-width:52rem) {
  .tool-intro {
    grid-template-columns:minmax(0,1fr); justify-items:start; text-align:left; align-items:center;
    padding:1rem 35% 1rem 1.15rem; gap:.18rem; border-radius:var(--radius-lg) var(--radius-lg) 0 0;
    border-right:none; border-bottom:1px solid var(--color-border-soft);
    background:linear-gradient(110deg,var(--color-accent-soft),transparent);
  }
  .tool-intro svg { position:absolute; right:1%; top:50%; transform:translateY(-50%); width:34%; max-width:10rem; }
  .tool-intro h2 { font-size:var(--text-base); margin:0; }
  .tool-form { grid-template-columns:minmax(0,1fr); }
}
@container(max-width:32rem) {
  .tool-fields { grid-template-columns:minmax(0,1fr); }
  .tool-fields .button { width:100%; }
  .tool-intro { padding-left:1rem; }
}
@media(max-width:23rem) { .form-tab span { display:none; } }
.data-table { width: 100%; border-collapse: collapse; font-size: var(--text-sm); }
.data-table thead th { white-space:nowrap; }
.data-table th, .data-table td { padding: 0.65rem 0.5rem; border-bottom: 1px solid var(--color-border-soft); text-align: left; }
.break-all { overflow-wrap:anywhere; }
@media(min-width:75.01rem) { .tool-link { min-width:12rem; } }
@media(max-width:75rem) {
  .shell--admin .manage-list td.tool-link { display:flex; align-items:center; }
  .tool-link::before { flex:none; }
}
.link-btn { background: none; border: none; padding: 0; color: var(--color-accent); font-size: var(--text-xs); cursor: pointer; }
.link-btn:disabled { opacity:.5; cursor:not-allowed; }
.uncertain { color:var(--color-warn); }
.link-btn--danger { color: var(--color-danger); }
.modal { width: min(640px, calc(100vw - 2rem)); padding: 0; border: 1px solid var(--color-border); border-radius: 14px; background: var(--color-surface-modal); color: var(--color-text); }
.modal::backdrop { background: var(--color-overlay); }
.modal__form { display: flex; flex-direction: column; gap: 0.8rem; padding: 1.25rem; }
.modal__title { margin: 0; font-size: 1.1rem; }
.log-list { list-style: none; margin: 0; padding: 0; max-height: 22rem; overflow-y: auto; font-size: var(--text-xs); }
.log-list li { padding: 0.5rem 0; border-bottom: 1px solid var(--color-border-soft); }
.err-line { color: var(--color-danger); margin-top: 0.2rem; }
</style>
