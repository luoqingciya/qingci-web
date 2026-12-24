<script setup lang="ts">
import FileUploader from '../../components/FileUploader.vue'
import { Folder } from '@lucide/vue'
import SelectField from '../../components/SelectField.vue'
import ConfigReview from '../../components/ConfigReview.vue'
import AdminListTools from '../../components/AdminListTools.vue'
import { useAdminPreference } from '../../composables/useAdminPreference'

import { useRoute } from 'vue-router'
import DomainLinks from '../../components/DomainLinks.vue'
import SiteHistory from '../../components/SiteHistory.vue'
import { matchesDomain } from '../../utils/domains'
import { computed, onMounted, reactive, ref } from 'vue'

import {
  createStaticSite,
  deleteSiteFile,
  deleteStaticSite,
  deployStaticSiteArchive,
  fetchSiteFiles,
  fetchStaticSites,
  updateStaticSite,
  uploadSiteFile,
  type SiteFileEntry,
  type StaticSite,
  type StaticSitePayload,
} from '../../api/platform'
import AdminNav from '../../components/AdminNav.vue'
import ContentPage from '../../components/ContentPage.vue'
import { useDialog } from '../../composables/useDialog'
import { useToast } from '../../composables/useToast'
import { formatDateTime } from '../../utils/format'

const toast = useToast()
const dialog = useDialog()

const sites = ref<StaticSite[]>([])
const loading = ref(true)
const saving = ref(false)
const siteDialogRef = ref<HTMLDialogElement | null>(null)
const deployAttempt = ref(0)
const deployDialogRef = ref<HTMLDialogElement | null>(null)
const filesDialogRef = ref<HTMLDialogElement | null>(null)
const editingId = ref<number | null>(null)

const form = reactive<StaticSitePayload>({
  name: '',
  slug: '',
  domain: '',
  mount_mode: 'both',
  enabled: true,
  spa_fallback: true,
  autoindex: false,
  require_auth: false,
  index_file: 'index.html',
  cache_assets: true,
  remark: '',
})

const deploySite = ref<StaticSite | null>(null)
const deployMode = ref<'replace' | 'merge'>('replace')
const deployStripRoot = ref(true)
const deployFile = ref<File | null>(null)
const deploying = ref(false)

const filesSite = ref<StaticSite | null>(null)
const filesPath = ref('')
const filesEntries = ref<SiteFileEntry[]>([])
const singleUploadInput = ref<HTMLInputElement | null>(null)

function fmtBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / 1024 / 1024).toFixed(2)} MB`
}

async function load(): Promise<void> {
  loading.value = true
  try {
    sites.value = await fetchStaticSites()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '加载静态站点失败')
  } finally {
    loading.value = false
  }
}

function openCreate(): void {
  editingId.value = null
  Object.assign(form, {
    name: '',
    slug: '',
    domain: '',
    mount_mode: 'both',
    enabled: true,
    spa_fallback: true,
    autoindex: false,
    require_auth: false,
    index_file: 'index.html',
    cache_assets: true,
    remark: '',
  })
  siteDialogRef.value?.showModal()
}

const review = ref<InstanceType<typeof ConfigReview>>()
let original: Record<string,unknown> = {}

function openEdit(site: StaticSite): void {
  editingId.value = site.id
  Object.assign(form, {
    name: site.name,
    slug: site.slug,
    domain: site.domain ?? '',
    mount_mode: site.mount_mode,
    enabled: site.enabled,
    spa_fallback: site.spa_fallback,
    autoindex: site.autoindex,
    require_auth: site.require_auth,
    index_file: site.index_file,
    cache_assets: site.cache_assets,
    remark: site.remark,
  })
  original = { ...form }
  siteDialogRef.value?.showModal()
}

async function submitForm(): Promise<void> {
  if (!form.name.trim() || (!editingId.value && !form.slug.trim())) {
    toast.error('请填写站点名称与标识 slug')
    return
  }
  if (editingId.value !== null && !await review.value?.review(original, { ...form })) return
  saving.value = true
  try {
    if (editingId.value === null) {
      await createStaticSite({ ...form, domain: form.domain?.trim() || null })
      toast.success('静态站点已创建')
    } else {
      await updateStaticSite(editingId.value, {
        ...form,
        domain: form.domain?.trim() || undefined,
        clear_domain: !form.domain?.trim(),
      })
      toast.success('站点配置已更新')
    }
    siteDialogRef.value?.close()
    await load()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '保存失败')
  } finally {
    saving.value = false
  }
}

async function handleDelete(site: StaticSite): Promise<void> {
  const ok = await dialog.confirm({
    title: '删除静态站点',
    message: `确认删除「${site.name}」及所有静态文件和历史版本吗？`,
    confirmText: '确认删除',
    tone: 'danger',
  })
  if (!ok) return
  try {
    await deleteStaticSite(site.id)
    toast.success('已删除站点')
    await load()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '删除失败')
  }
}

function openDeploy(site: StaticSite): void {
  deploySite.value = site
  deployAttempt.value++
  deployMode.value = 'replace'
  deployStripRoot.value = true
  deployFile.value = null
  deployDialogRef.value?.showModal()
}


async function submitDeploy(): Promise<void> {
  if (!deploySite.value || !deployFile.value) {
    toast.error('请选择 .zip 或 .tar.gz 压缩包')
    return
  }
  deploying.value = true
  try {
    const res = await deployStaticSiteArchive(
      deploySite.value.id,
      deployFile.value,
      deployMode.value,
      deployStripRoot.value,
    )
    toast.success(`部署成功：共解压 ${res.unpacked_files} 个文件（${fmtBytes(res.unpacked_bytes)}）`)
    deployDialogRef.value?.close()
    await load()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '部署失败')
  } finally {
    deploying.value = false
  }
}

async function openFiles(site: StaticSite, path = ''): Promise<void> {
  confirmPath.value = undefined
  filesSite.value = site
  filesPath.value = path
  try {
    const res = await fetchSiteFiles(site.id, path)
    filesPath.value = res.path
    filesEntries.value = res.entries
    if (!filesDialogRef.value?.open) filesDialogRef.value?.showModal()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '读取文件列表失败')
  }
}

function goParentDir(): void {
  if (!filesSite.value || !filesPath.value) return
  const parts = filesPath.value.split('/').filter(Boolean)
  parts.pop()
  void openFiles(filesSite.value, parts.join('/'))
}

async function onUploadSingle(e: Event): Promise<void> {
  const input = e.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file || !filesSite.value) return
  try {
    await uploadSiteFile(filesSite.value.id, file, filesPath.value)
    toast.success(`已上传 ${file.name}`)
    await openFiles(filesSite.value, filesPath.value)
    await load()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '上传失败')
  } finally {
    input.value = ''
  }
}

async function handleDeleteFile(entry: SiteFileEntry): Promise<void> {
  if (!filesSite.value) return
  try {
    await deleteSiteFile(filesSite.value.id, entry.path)
    toast.success(`已删除 ${entry.name}`)
    await openFiles(filesSite.value, filesPath.value)
    await load()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '删除失败')
  }
}

onMounted(load)

const selected = ref<number[]>([])
const hidden = useAdminPreference<string[]>('sites-hidden', [])
const sort = useAdminPreference('sites-sort', '默认排序')
const historySite = ref<StaticSite>()
const confirmPath = ref<string>()

const route = useRoute()
const domain = computed(() => String(route.query.domain ?? ''))
const visible = computed(() => {
  const rows = sites.value.filter(r => !domain.value || matchesDomain(domain.value, r.domain ?? ''))
  if (sort.value === '名称升序') return rows.sort((a,b) => a.name.localeCompare(b.name,'zh'))
  if (sort.value === '最近部署') return rows.sort((a,b) => (b.last_deployed_at ?? '').localeCompare(a.last_deployed_at ?? ''))
  return rows
})
function batchAction(id: number, action: string) {
  return updateStaticSite(id, { enabled:action === '启用' })
}
</script>

<template>
  <ContentPage area="admin" :data-list-ready="!loading" title="静态网站托管">
    <AdminNav />
    <ConfigReview ref="review" />
    <div class="sites-page">
      <header class="page-head">
        <div>
          <h1 class="page-title">静态网站托管</h1>
          <p class="muted">上传发布包，配置域名、访问权限或回滚到历史版本。</p>
        </div>
        <button class="button button--primary" type="button" @click="openCreate">新建静态站点</button>
      </header>

      <p v-if="domain">{{ domain }} · <RouterLink class="link" :to="route.path">清除域名筛选</RouterLink></p>
    <AdminListTools v-model:sort="sort" v-model:hidden="hidden" v-model:selected="selected"
      :ids="visible.map(i => i.id)" :sorts="['默认排序', '名称升序', '最近部署']" :columns="['模式 / 特性', '文件 / 体积', '最近部署']"
      :actions="['启用', '停用']" :apply="batchAction" @reload="load()" />
      <section class="table-card">
        <p v-if="loading" class="empty-tip">加载中…</p>
        <p v-else-if="!sites.length" class="empty-tip">暂无托管站点，点击右上角「新建静态站点」开始。</p>
        <p v-else-if="!visible.length" class="empty-tip">该域名暂无匹配记录。</p>
        <div v-else class="table-wrapper">
          <table class="data-table manage-list">
            <thead>
              <tr>
                <th>名称 / 访问入口</th>
                <th v-if="!hidden.includes('模式 / 特性')">模式 / 特性</th>
                <th v-if="!hidden.includes('文件 / 体积')">文件 / 体积</th>
                <th v-if="!hidden.includes('最近部署')">最近部署</th>
                <th>操作</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="s in visible" :key="s.id">
                <th>
                <input v-model="selected" class="row-check" type="checkbox" :value="s.id" :aria-label="'选择' + s.name" />
                  <div class="cell-title">{{ s.name }} <span class="muted">({{ s.slug }})</span></div>
                  <div class="cell-links">
                    <a v-if="s.mount_mode !== 'domain'" :href="s.subpath_url" target="_blank" rel="noopener">{{ s.subpath_url }}</a>
                    <a v-if="s.domain" :href="`https://${s.domain}`" target="_blank" rel="noopener">{{ s.domain }}</a>
                  </div>
                  <DomainLinks :domain="s.domain ?? ''" from="sites" />
                </th>
                <td v-if="!hidden.includes('模式 / 特性')" data-label="模式 / 特性">
                  <div class="pill-row">
                    <span class="pill" :class="s.enabled ? 'pill--ok' : 'pill--muted'">{{ s.enabled ? '启用' : '停用' }}</span>
                    <span v-if="s.spa_fallback" class="pill pill--info">SPA</span>
                    <span v-if="s.require_auth" class="pill pill--warn">SSO 保护</span>
                    <span v-if="s.autoindex" class="pill pill--muted">目录浏览</span>
                  </div>
                </td>
                <td v-if="!hidden.includes('文件 / 体积')" data-label="文件 / 体积">{{ s.file_count }} 文件 · {{ fmtBytes(s.total_bytes) }}</td>
                <td v-if="!hidden.includes('最近部署')" data-label="最近部署" class="muted">{{ s.last_deployed_at ? formatDateTime(s.last_deployed_at) : '未部署' }}</td>
                <td class="actions-cell">
                  <button class="link-btn" type="button" @click="openDeploy(s)">上传发布包</button>
                  <button class="link-btn" type="button" @click="openFiles(s)">文件</button>
                  <details class="site-extra" @keydown.esc="($event.currentTarget as HTMLDetailsElement).open = false">
                    <summary>更多操作</summary>
                    <button class="link-btn" type="button" @click="historySite = s">部署历史</button>
                    <button class="link-btn" type="button" @click="openEdit(s)">设置</button>
                    <button class="link-btn link-btn--danger" type="button" @click="handleDelete(s)">删除</button>
                  </details>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>
    </div>

    <SiteHistory v-if="historySite" :site="historySite" @close="historySite = undefined" @restored="load" />
    <!-- 新建/编辑弹窗 -->
    <dialog ref="siteDialogRef" class="modal" aria-labelledby="site-dlg-title">
      <form class="modal__form" @submit.prevent="submitForm">
        <h2 id="site-dlg-title" class="modal__title">{{ editingId === null ? '新建静态站点' : '站点设置' }}</h2>
        <div class="form-row">
          <label class="field">
            <span>站点名称</span>
            <input v-model="form.name" class="input" required placeholder="例如：个人文档站" />
          </label>
          <label class="field">
            <span>站点标识 (slug)</span>
            <input v-model="form.slug" class="input" :disabled="editingId !== null" required placeholder="docs" pattern="[a-z0-9][a-z0-9-]*" />
          </label>
        </div>
        <div class="form-row">
          <label class="field">
            <span>独立域名（可选，自动匹配 SSL 证书）</span>
            <input v-model="form.domain" class="input" placeholder="docs.example.com" />
          </label>
          <div class="field">
            <span>挂载模式</span>
            <SelectField v-model="form.mount_mode" aria-label="访问模式"
                :options="[{ value:'both', label:'域名 + 子路径 (/s/slug/)' }, { value:'subpath', label:'仅子路径 (/s/slug/)' }, { value:'domain', label:'仅独立域名' }]" />
          </div>
        </div>
        <div class="form-row">
          <label class="field">
            <span>默认首页文件</span>
            <input v-model="form.index_file" class="input" placeholder="index.html" />
          </label>
          <label class="field">
            <span>备注</span>
            <input v-model="form.remark" class="input" placeholder="可选说明" />
          </label>
        </div>
        <div class="checks-row">
          <label class="check"><input v-model="form.enabled" type="checkbox" /> <span>启用站点</span></label>
          <label class="check"><input v-model="form.spa_fallback" type="checkbox" /> <span>SPA 路由回退</span></label>
          <label class="check"><input v-model="form.cache_assets" type="checkbox" /> <span>缓存 /assets/</span></label>
          <label class="check"><input v-model="form.autoindex" type="checkbox" /> <span>允许目录浏览</span></label>
          <label class="check"><input v-model="form.require_auth" type="checkbox" /> <span>需管理员登录 (SSO)</span></label>
        </div>
        <div class="modal__actions">
          <button class="button" type="button" @click="siteDialogRef?.close()">取消</button>
          <button class="button button--primary" type="submit" :disabled="saving">{{ saving ? '保存中…' : '保存' }}</button>
        </div>
      </form>
    </dialog>

    <!-- 上传发布包弹窗 -->
    <dialog ref="deployDialogRef" class="modal" aria-labelledby="deploy-dlg-title">
      <form class="modal__form" @submit.prevent="submitDeploy">
        <h2 id="deploy-dlg-title" class="modal__title">发布静态包：{{ deploySite?.name }}</h2>
        <FileUploader :key="deployAttempt" accept=".zip,.tar.gz,.tgz" :disabled="deploying"
          label="选择或拖入发布包" hint="支持 ZIP、TAR.GZ 和 TGZ，最大 200 MB"
          :max-size="200 * 1024 * 1024" @select="deployFile = $event[0]" />
        <div class="form-row">
          <div class="field">
            <span>发布模式</span>
            <SelectField v-model="deployMode" aria-label="发布模式"
                :options="[{ value:'replace', label:'原子全量替换（推荐）' }, { value:'merge', label:'增量覆盖合并' }]" />
          </div>
          <label class="check" style="align-self: end; padding-bottom: 0.45rem">
            <input v-model="deployStripRoot" type="checkbox" />
            <span>自动剥离顶层目录（如 dist/）</span>
          </label>
        </div>
        <p class="muted">{{ deployMode === 'replace' ? '将替换全部线上文件' : '同名文件将被覆盖，其他文件保留' }}，自动保存最近 5 份历史快照。</p>
        <div class="modal__actions">
          <button class="button" type="button" @click="deployDialogRef?.close()">取消</button>
          <button class="button button--primary" type="submit" :disabled="deploying || !deployFile">{{ deploying ? '解压部署中…' : '开始发布' }}</button>
        </div>
      </form>
    </dialog>

    <!-- 文件管理弹窗 -->
    <dialog ref="filesDialogRef" class="modal modal--wide" aria-labelledby="files-dlg-title">
      <div class="modal__form">
        <div class="files-head">
          <h2 id="files-dlg-title" class="modal__title">文件管理：{{ filesSite?.name }} /{{ filesPath }}</h2>
          <div class="head-actions">
            <button v-if="filesPath" class="button button--sm" type="button" @click="goParentDir">上级目录</button>
            <input ref="singleUploadInput" type="file" class="sr-only" @change="onUploadSingle" />
            <button class="button button--sm button--primary" type="button" @click="singleUploadInput?.click()">上传单文件</button>
            <button class="button button--sm" type="button" @click="filesDialogRef?.close()">关闭</button>
          </div>
        </div>
        <p v-if="!filesEntries.length" class="empty-tip">当前目录为空。</p>
        <ul v-else class="file-list">
          <li v-for="entry in filesEntries" :key="entry.path" class="file-row">
            <button v-if="entry.is_dir && filesSite" class="link-btn" type="button" @click="openFiles(filesSite, entry.path)">
              <Folder :size="16" aria-hidden="true" /> {{ entry.name }}/
            </button>
            <span v-else>{{ entry.name }}</span>
            <div class="file-meta">
              <span class="muted">{{ entry.is_dir ? '目录' : fmtBytes(entry.size) }}</span>
              <template v-if="confirmPath === entry.path">
                <button class="link-btn" @click="confirmPath = undefined">取消</button>
                <button class="link-btn link-btn--danger" @click="handleDeleteFile(entry)">确认删除{{ entry.is_dir ? '整个目录' : '文件' }}</button>
              </template>
              <button v-else class="link-btn link-btn--danger" @click="confirmPath = entry.path">删除</button>
            </div>
          </li>
        </ul>
      </div>
    </dialog>
  </ContentPage>
</template>

<style scoped>
.sites-page { display: flex; flex-direction: column; gap: 1.15rem; }
.page-head { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: flex-start; gap: 1rem; }
.page-title { margin: 0; font-size: 1.5rem; font-weight: 600; }
.muted { color: var(--color-text-muted); font-size: var(--text-xs); margin: 0.3rem 0 0; }
.table-card { min-width:0; border-top:1px solid var(--color-border); }
.empty-tip { text-align: center; padding: 2rem; color: var(--color-text-muted); }
.table-wrapper { overflow-x: auto; }
.data-table { width: 100%; border-collapse: collapse; font-size: var(--text-sm); }
.data-table th, .data-table td { padding: 0.7rem 0.6rem; border-bottom: 1px solid var(--color-border-soft); text-align: left; }
.cell-title { font-weight: 600; }
.cell-links { display: flex; flex-wrap: wrap; gap: 0.65rem; font-size: 0.72rem; margin-top: 0.2rem; }
.pill-row { display: flex; flex-wrap: wrap; gap: 0.3rem; }
.pill { display: inline-flex; padding: 0.14rem 0.45rem; border-radius: var(--radius-pill); font-size: 0.7rem; }
.pill--ok { background: var(--color-ok-bg); color: var(--color-ok); }
.pill--warn { background: var(--color-warn-bg); color: var(--color-warn); }
.pill--info { background: var(--color-accent-soft); color: var(--color-accent); }
.pill--muted { background: var(--color-surface-soft); color: var(--color-text-muted); }
.actions-cell { display: flex; flex-wrap: wrap; gap: 0.6rem; white-space: nowrap; }
.link-btn { background: none; border: none; padding: 0; color: var(--color-accent); font-size: var(--text-xs); cursor: pointer; }
.link-btn--danger { color: var(--color-danger); }
.modal { width: min(560px, calc(100vw - 2rem)); padding: 0; border: 1px solid var(--color-border); border-radius: 14px; background: var(--color-surface-modal); color: var(--color-text); }
.modal--wide { width: min(680px, calc(100vw - 2rem)); }
.modal::backdrop { background: var(--color-overlay); }
.modal__form { display: flex; flex-direction: column; gap: 0.85rem; padding: 1.35rem; }
.modal__title { margin: 0; font-size: 1.15rem; }
.form-row { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 0.8rem; }
.field { display: flex; flex-direction: column; gap: 0.3rem; font-size: var(--text-xs); color: var(--color-text-secondary); }
.checks-row { display: flex; flex-wrap: wrap; gap: 0.85rem; font-size: var(--text-xs); }
.check { display: inline-flex; align-items: center; gap: 0.4rem; }
.modal__actions { display: flex; justify-content: flex-end; gap: 0.6rem; }
.files-head { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: center; gap: 0.6rem; }
.head-actions { display: flex; gap: 0.45rem; }
.file-list { list-style: none; margin: 0; padding: 0; max-height: 22rem; overflow-y: auto; }
.file-row { display: flex; justify-content: space-between; align-items: center; padding: 0.5rem 0.2rem; border-bottom: 1px solid var(--color-border-soft); font-size: var(--text-xs); }
.file-meta { display: flex; gap: 0.8rem; align-items: center; }
.sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0, 0, 0, 0); }
.site-extra {font-size:var(--text-xs)}
.site-extra summary {cursor:pointer;color:var(--color-text-secondary);padding-block:.55rem}
.site-extra[open] {flex-basis:100%}
.site-extra .link-btn {margin-right:.6rem}
.cell-title,.cell-links a {overflow-wrap:anywhere}
.actions-cell .link-btn {min-height:2.25rem}
</style>
