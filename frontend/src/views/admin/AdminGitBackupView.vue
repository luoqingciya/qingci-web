<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import {
  ArchiveRestore, ArrowLeftRight, CircleOff, CloudUpload, FolderGit2, GitBranch, Globe,
  KeyRound, Plus, RefreshCw, Settings2, Terminal, Workflow,
} from '@lucide/vue'

import { ApiError, NETWORK_ERROR_CODE } from '../../api/client'
import { gitBackup, type GitBackupStatus, type GitRepo } from '../../api/gitBackup'
import AdminDisclosure from '../../components/AdminDisclosure.vue'
import ContentPage from '../../components/ContentPage.vue'
import PageState from '../../components/PageState.vue'
import RepoDialog from '../../components/git-backup/RepoDialog.vue'
import StorageDialog from '../../components/git-backup/StorageDialog.vue'
import { backupState, modeNames, needsBinding, type RepoAction } from '../../components/git-backup/model'
import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
import { useToast } from '../../composables/useToast'
import { formatFileSize } from '../../utils/file'
import { formatDateTime } from '../../utils/format'

const toast = useToast()
const dialog = useDialog()
const status = ref<GitBackupStatus>()
const storage = computed(() => status.value?.storage)
const loading = ref(false)
const error = ref('')
const running = ref('')
const changing = ref(false)
const busy = computed(() => loading.value || !!running.value || changing.value)
const editStorage = ref(false)
const action = ref<RepoAction>()

async function refresh() {
  if (loading.value) return
  loading.value = true
  error.value = ''
  try {
    status.value = await gitBackup.status()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '未能读取 Git 备份状态'
  } finally {
    loading.value = false
  }
}

function update(repo: GitRepo) {
  const repos = status.value!.repos
  const index = repos.findIndex(item => item.slug === repo.slug)
  if (index === -1) repos.unshift(repo)
  else repos[index] = repo
}

async function switchMode() {
  if (!status.value) return
  const target = status.value.mode === 'actions' ? 'local' : 'actions'
  const count = status.value.repos.filter(repo => repo.has_token).length
  if (!await dialog.confirm({
    title: `全站切换到 ${modeNames[target]}？`,
    message: `切换后，全站只接受 ${modeNames[target]}。` +
      (count ? `全部 ${count} 个推送凭据立即失效，切回也不会恢复。请为各仓库重新生成凭据。` : '') +
      '仓库、暂存数据和备份会保留。',
    confirmText: '确认切换', tone: 'warn',
  })) return
  changing.value = true
  try {
    await gitBackup.setMode(target)
    toast.success(`全站已切换到 ${modeNames[target]}`)
    status.value = undefined
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '切换失败')
  } finally {
    await refresh()
    changing.value = false
  }
}

async function revoke(repo: GitRepo) {
  if (!await dialog.confirm({
    title: '撤销推送凭据？',
    message: `撤销后，${repo.slug} 将停止接收推送。已暂存的代码和对象存储中的备份会保留。`,
    confirmText: '撤销凭据', tone: 'danger',
  })) return
  changing.value = true
  try {
    update(await gitBackup.revoke(repo.slug))
    toast.success('推送凭据已撤销')
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '撤销失败')
    await refresh()
  } finally {
    changing.value = false
  }
}

async function run(repo: GitRepo) {
  running.value = repo.slug
  try {
    const result = await gitBackup.run(repo.slug)
    update(result)
    if (result.last_error) toast.error(result.last_error)
    else toast.success(`${repo.slug} 已备份到对象存储`)
  } catch (err) {
    if (err instanceof ApiError && err.code === NETWORK_ERROR_CODE) {
      toast.error('未收到备份结果，服务器可能仍在上传。请稍后刷新状态。')
    } else toast.error(err instanceof Error ? err.message : '备份失败')
    await refresh()
  } finally {
    running.value = ''
  }
}

function storageSaved() {
  editStorage.value = false
  toast.success('对象存储设置已保存')
  void refresh()
}

onMounted(() => {
  setPageMeta({ title: 'Git 备份' })
  void refresh()
})
</script>

<template>
  <ContentPage area="admin">
    <header class="head">
      <div>
        <h1 class="title">Git 备份</h1>
        <p class="hint">服务器暂存推送，定时只上传有变化的仓库，每个仓库生成一个 .bundle 文件。</p>
      </div>
      <div class="head__actions">
        <button class="button" :disabled="busy" @click="refresh"><RefreshCw :size="16" />刷新状态</button>
        <button class="button button--primary" :disabled="!status || busy" @click="action = { kind: 'add' }">
          <Plus :size="17" />添加仓库
        </button>
      </div>
    </header>

    <PageState v-if="!status && loading" kind="loading" title="正在读取 Git 备份状态…" />
    <PageState v-else-if="!status" kind="error" title="加载失败" :description="error" action-label="重试" @action="refresh" />
    <template v-if="status && storage">
      <p v-if="error" class="hint hint--error" role="alert">{{ error }}。当前显示上次读取的状态。</p>
      <section class="overview" aria-label="备份设置">
        <div class="destination">
          <Globe aria-hidden="true" />
          <div><small>接收域名</small><strong>{{ status.host }}</strong></div>
        </div>
        <div class="destination">
          <component :is="status.mode === 'actions' ? Workflow : Terminal" aria-hidden="true" />
          <div>
            <small>全站推送来源</small>
            <strong>{{ modeNames[status.mode] }}</strong>
          </div>
          <button class="link" :disabled="busy" aria-label="切换全站推送来源" @click="switchMode">
            <ArrowLeftRight :size="15" />切换
          </button>
        </div>
        <div class="destination">
          <CloudUpload aria-hidden="true" />
          <div>
            <small>对象存储<span v-if="storage.configured"> · {{ storage.enabled ? `每 ${storage.interval_hours} 小时` : '仅手动' }}</span></small>
            <strong>{{ storage.configured ? storage.bucket : '尚未配置' }}</strong>
          </div>
        </div>
        <button class="button" :disabled="busy" @click="editStorage = true">
          <Settings2 :size="17" />存储与计划
        </button>
      </section>
      <p v-if="!storage.configured && status.repos.length" class="hint">
        目前仅在服务器暂存代码。请先配置对象存储，再执行备份。
      </p>

      <h2 class="card-title">仓库 <span>{{ status.repos.length }}</span></h2>
      <PageState v-if="!status.repos.length" kind="empty" :icon="FolderGit2" title="还没有接入仓库"
        description="先在 GitHub Actions 与本机 Git 推送中选择一种全站来源。添加仓库后即可获取凭据和接入说明。"
      />
      <div v-else class="repos">
        <article v-for="repo in status.repos" :key="repo.slug" class="repo">
          <div>
            <h3><GitBranch :size="17" />{{ repo.slug }}</h3>
            <small v-if="needsBinding(repo)" class="warning">尚未绑定 GitHub 仓库</small>
            <template v-else>
              <small v-if="repo.mode === 'actions'">{{ repo.github_repo }}</small>
              <small v-if="!repo.has_token" class="warning">无有效推送凭据</small>
            </template>
          </div>
          <div>
            <span class="state" :class="backupState(repo).tone">{{ backupState(repo).text }}</span>
            <small v-if="repo.last_push_at">推送于 {{ formatDateTime(repo.last_push_at) }}</small>
            <small v-if="repo.last_backup_at">
              备份于 {{ formatDateTime(repo.last_backup_at) }}
              <template v-if="repo.last_bytes != null"> · {{ formatFileSize(repo.last_bytes) }}</template>
            </small>
          </div>
          <div class="tools">
            <button v-if="needsBinding(repo)" class="link" :disabled="busy" @click="action = { kind: 'change', repo }">绑定仓库</button>
            <button v-else-if="!repo.has_token" class="link" :disabled="busy" @click="action = { kind: 'rotate', repo }">生成凭据</button>
            <button v-else class="link" :disabled="busy" @click="action = { kind: 'guide', repo }">接入说明</button>
            <button class="button button--sm" :disabled="busy || !storage.configured || !repo.has_data"
              :title="!storage.configured ? '请先配置对象存储' : !repo.has_data ? '请先推送代码' : '即使分支和标签没有变化，也会上传一份备份'"
              @click="run(repo)">
              <CloudUpload :size="16" />{{ running === repo.slug ? '备份中…' : '立即备份' }}
            </button>
            <AdminDisclosure v-if="repo.last_key || repo.has_token || (repo.mode === 'actions' && repo.github_repo)"
              actions compact :label="repo.slug + ' 更多操作'">
              <button v-if="repo.last_key" :disabled="busy" @click="action = { kind: 'restore', repo }">
                <ArchiveRestore />备份与恢复
              </button>
              <button v-if="repo.mode === 'actions' && repo.github_repo" :disabled="busy" @click="action = { kind: 'change', repo }">
                <ArrowLeftRight />更改仓库绑定
              </button>
              <button v-if="repo.has_token" :disabled="busy" @click="action = { kind: 'rotate', repo }">
                <KeyRound />重新生成凭据
              </button>
              <button v-if="repo.has_token" class="is-danger" :disabled="busy" @click="revoke(repo)"><CircleOff />撤销凭据</button>
            </AdminDisclosure>
          </div>
          <p v-if="repo.last_error" class="hint hint--error">{{ repo.last_error }}</p>
        </article>
      </div>

      <StorageDialog v-if="editStorage" :saved="storage" @saved="storageSaved" @close="editStorage = false" />
      <RepoDialog v-if="action" :action="action" :host="status.host" :mode="status.mode" @update="update" @close="action = undefined" />
    </template>
  </ContentPage>
</template>

<style scoped>
.head .hint { margin:.5rem 0 0; }
.head__actions,.tools,h3,.destination,.state { display:flex; align-items:center; gap:.55rem; }
.overview,.repo { display:grid; grid-template-columns:minmax(0,1fr) minmax(0,1fr) auto; align-items:center; gap:1.5rem; overflow-wrap:anywhere; }
.overview {
  grid-template-columns:minmax(0,1fr) auto minmax(0,1fr) auto;
  padding:clamp(1rem,2vw,1.5rem); border-radius:var(--radius-lg); border:1px solid var(--color-border);
  background:linear-gradient(105deg,var(--color-accent-soft),transparent 60%),var(--color-surface);
  margin-bottom:.7rem;
}
.destination { gap:1rem; }
.destination .link { gap:.3rem; }
.destination svg,h3 svg { color:var(--color-accent); flex:none; }
small { display:block; color:var(--color-text-muted); font-size:var(--text-xs); line-height:1.7; }
strong,h3 { font-weight:600; font-size:var(--text-base); margin:0; }
.card-title { margin:2rem 0 .75rem; }
.card-title span { margin-left:.4rem; font-weight:400; color:var(--color-text-muted); }
.repos { container-type:inline-size; }
.repo { border-top:1px solid var(--color-border); padding:1.25rem 0; gap:.75rem 1rem; }
.repo small { margin-top:.3rem; }
.repo p { grid-column:1/-1; margin:0; }
.tools { gap:.9rem; }
.state { font-size:var(--text-sm); gap:.45rem; color:var(--color-text-muted); }
.state::before { content:''; width:.45rem; height:.45rem; border-radius:50%; background:currentColor; }
.state.ok { color:var(--color-ok); }
.state.error { color:var(--color-danger); }
.state.pending,.warning { color:var(--color-warn); }
@container (max-width: 48rem) {
  .repo { grid-template-columns:minmax(0,1fr) minmax(0,1fr); }
  .tools { grid-column:1/-1; gap:.65rem; flex-wrap:wrap; }
  .tools .disclosure { margin-left:auto; }
}
@container (max-width: 27rem) {
  .repo { grid-template-columns:minmax(0,1fr); }
}
@media (min-width:42rem) and (max-width:75rem) {
  .overview { grid-template-columns:minmax(0,1fr) auto; }
}
@media (max-width:42rem) {
  .overview { grid-template-columns:minmax(0,1fr); gap:1rem; }
  .head__actions { width:100%; flex-wrap:wrap; }
  .head__actions .button { flex:1 0 auto; }
}
</style>
