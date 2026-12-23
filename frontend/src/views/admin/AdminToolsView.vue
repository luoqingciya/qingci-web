<script setup lang="ts">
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
import { useToast } from '../../composables/useToast'
import { formatDateTime } from '../../utils/format'

const toast = useToast()
const tab = ref<'links' | 'pastes' | 'drops' | 'cron'>('links')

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
  const [l, p, d, c] = await Promise.all([
    fetchShortLinks().catch(() => []),
    fetchPastes().catch(() => []),
    fetchFileDrops().catch(() => []),
    fetchCronJobs().catch(() => []),
  ])
  links.value = l
  pastes.value = p
  drops.value = d
  jobs.value = c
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
  await deleteShortLink(id)
  links.value = await fetchShortLinks()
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
  await deletePaste(id)
  pastes.value = await fetchPastes()
}

function onPickDrop(e: Event): void {
  const input = e.target as HTMLInputElement
  dropForm.file = input.files?.[0] ?? null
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
    Object.assign(dropForm, { file: null, password: '', remark: '', max_downloads: null })
    toast.success(`上传成功：${res.share_path}`)
    drops.value = await fetchFileDrops()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '上传失败')
  }
}

async function removeDrop(id: number): Promise<void> {
  await deleteFileDrop(id)
  drops.value = await fetchFileDrops()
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
  await deleteCronJob(id)
  jobs.value = await fetchCronJobs()
}

onMounted(loadAll)
</script>

<template>
  <ContentPage area="admin" title="个人工具箱">
    <AdminNav />
    <div class="tools-page">
      <header class="page-head">
        <h1 class="page-title">个人工具箱（Rust 驱动）</h1>
        <p class="muted">短链接、AES-256-GCM 加密剪贴板、文件中转站与 HTTP 定时任务 / Webhook 自动化中心。</p>
      </header>

      <div class="tabs" role="tablist">
        <button class="tab" :class="{ 'tab--active': tab === 'links' }" type="button" @click="tab = 'links'">短链接 ({{ links.length }})</button>
        <button class="tab" :class="{ 'tab--active': tab === 'pastes' }" type="button" @click="tab = 'pastes'">加密剪贴板 ({{ pastes.length }})</button>
        <button class="tab" :class="{ 'tab--active': tab === 'drops' }" type="button" @click="tab = 'drops'">文件中转 ({{ drops.length }})</button>
        <button class="tab" :class="{ 'tab--active': tab === 'cron' }" type="button" @click="tab = 'cron'">定时任务 ({{ jobs.length }})</button>
      </div>

      <!-- 短链接 -->
      <section v-show="tab === 'links'" class="card panel">
        <form class="inline-form" @submit.prevent="addLink">
          <input v-model="linkForm.code" class="input" placeholder="自定义短码（留空随机）" />
          <input v-model="linkForm.target_url" class="input wide" type="url" required placeholder="https://目标地址" />
          <input v-model="linkForm.title" class="input" placeholder="备注标题" />
          <button class="button button--primary" type="submit">创建短链</button>
        </form>
        <table v-if="links.length" class="data-table">
          <thead><tr><th>短链</th><th>目标地址</th><th>点击</th><th>操作</th></tr></thead>
          <tbody>
            <tr v-for="l in links" :key="l.id">
              <td><a :href="l.short_path" target="_blank">{{ l.short_path }}</a></td>
              <td class="break-all muted">{{ l.target_url }}</td>
              <td>{{ l.clicks }}{{ l.max_clicks ? ` / ${l.max_clicks}` : '' }}</td>
              <td class="actions-cell">
                <button class="link-btn" type="button" @click="copyUrl(l.short_path)">复制</button>
                <button class="link-btn link-btn--danger" type="button" @click="removeLink(l.id)">删除</button>
              </td>
            </tr>
          </tbody>
        </table>
      </section>

      <!-- 加密剪贴板 -->
      <section v-show="tab === 'pastes'" class="card panel">
        <form class="stack-form" @submit.prevent="addPaste">
          <div class="form-row">
            <input v-model="pasteForm.title" class="input" placeholder="标题（可选）" />
            <input v-model="pasteForm.language" class="input" placeholder="语言（text / json / sh）" />
            <input v-model="pasteForm.password" class="input" type="password" placeholder="访问密码（可选）" />
            <input v-model.number="pasteForm.expire_hours" class="input" type="number" min="0" placeholder="过期小时（0永不）" />
          </div>
          <textarea v-model="pasteForm.content" class="input" rows="4" required placeholder="输入需要加密暂存的文本或代码…" />
          <div class="form-foot">
            <label class="check"><input v-model="pasteForm.burn_after_read" type="checkbox" /> <span>阅后即焚</span></label>
            <button class="button button--primary" type="submit">加密生成分享链接</button>
          </div>
        </form>
        <table v-if="pastes.length" class="data-table">
          <thead><tr><th>分享链接</th><th>标题</th><th>保护</th><th>查看</th><th>操作</th></tr></thead>
          <tbody>
            <tr v-for="p in pastes" :key="p.id">
              <td><a :href="p.share_path" target="_blank">{{ p.share_path }}</a></td>
              <td>{{ p.title || '未命名' }}</td>
              <td>{{ p.has_password ? '密码' : '无' }}{{ p.burn_after_read ? ' · 阅后即焚' : '' }}</td>
              <td>{{ p.views }}</td>
              <td class="actions-cell">
                <button class="link-btn" type="button" @click="copyUrl(p.share_path)">复制</button>
                <button class="link-btn link-btn--danger" type="button" @click="removePaste(p.id)">销毁</button>
              </td>
            </tr>
          </tbody>
        </table>
      </section>

      <!-- 文件中转站 -->
      <section v-show="tab === 'drops'" class="card panel">
        <form class="inline-form" @submit.prevent="addDrop">
          <input class="input" type="file" required @change="onPickDrop" />
          <input v-model="dropForm.password" class="input" type="password" placeholder="提取码（可选）" />
          <input v-model.number="dropForm.max_downloads" class="input" type="number" min="1" placeholder="下载上限" />
          <input v-model.number="dropForm.expire_hours" class="input" type="number" min="0" placeholder="有效小时" />
          <button class="button button--primary" type="submit">上传分享</button>
        </form>
        <table v-if="drops.length" class="data-table">
          <thead><tr><th>提取页</th><th>文件名</th><th>大小</th><th>下载</th><th>操作</th></tr></thead>
          <tbody>
            <tr v-for="d in drops" :key="d.id">
              <td><a :href="d.share_path" target="_blank">{{ d.share_path }}</a></td>
              <td>{{ d.filename }}</td>
              <td>{{ fmtBytes(d.size_bytes) }}</td>
              <td>{{ d.downloads }}{{ d.max_downloads ? ` / ${d.max_downloads}` : '' }}</td>
              <td class="actions-cell">
                <button class="link-btn" type="button" @click="copyUrl(d.share_path)">复制</button>
                <button class="link-btn link-btn--danger" type="button" @click="removeDrop(d.id)">删除</button>
              </td>
            </tr>
          </tbody>
        </table>
      </section>

      <!-- 定时任务 -->
      <section v-show="tab === 'cron'" class="card panel">
        <form class="inline-form" @submit.prevent="addCron">
          <input v-model="cronForm.name" class="input" required placeholder="任务名称" />
          <select v-model="cronForm.method" class="input"><option>GET</option><option>POST</option><option>HEAD</option></select>
          <input v-model="cronForm.url" class="input wide" type="url" required placeholder="https://保活或Webhook地址" />
          <input v-model.number="cronForm.interval_minutes" class="input" type="number" min="1" placeholder="间隔分钟" />
          <button class="button button--primary" type="submit">添加任务</button>
        </form>
        <table v-if="jobs.length" class="data-table">
          <thead><tr><th>名称 / URL</th><th>周期</th><th>最近状态</th><th>操作</th></tr></thead>
          <tbody>
            <tr v-for="j in jobs" :key="j.id">
              <td><div>{{ j.name }}</div><div class="muted">{{ j.method }} {{ j.url }}</div></td>
              <td>{{ j.schedule_type === 'daily' ? `每日 ${j.daily_hour}:${String(j.daily_minute).padStart(2, '0')}` : `每 ${j.interval_minutes} 分钟` }}</td>
              <td>{{ j.last_status }}{{ j.last_http_code ? ` (${j.last_http_code})` : '' }}{{ j.last_duration_ms ? ` · ${j.last_duration_ms}ms` : '' }}</td>
              <td class="actions-cell">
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
.tab--active { border-color: var(--color-accent-border); background: var(--color-accent-soft); color: var(--color-accent); }
.panel { display: flex; flex-direction: column; gap: 1rem; padding: 1.15rem; }
.inline-form { display: flex; flex-wrap: wrap; gap: 0.6rem; }
.inline-form .wide { flex: 1; min-width: 14rem; }
.stack-form { display: flex; flex-direction: column; gap: 0.65rem; }
.form-row { display: grid; grid-template-columns: repeat(auto-fit, minmax(10rem, 1fr)); gap: 0.6rem; }
.form-foot { display: flex; justify-content: space-between; align-items: center; gap: 0.75rem; }
.check { display: inline-flex; align-items: center; gap: 0.4rem; font-size: var(--text-xs); }
.data-table { width: 100%; border-collapse: collapse; font-size: var(--text-sm); }
.data-table th, .data-table td { padding: 0.65rem 0.5rem; border-bottom: 1px solid var(--color-border-soft); text-align: left; }
.break-all { word-break: break-all; }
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
