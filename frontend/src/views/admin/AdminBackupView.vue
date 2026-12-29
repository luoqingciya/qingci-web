<script setup lang="ts">
import { useSaveShortcut } from '../../composables/useSaveShortcut'

/**
 * 后台 WebDAV 全量/增量备份与恢复管理页。
 *
 * 功能：
 * 1. 配置 WebDAV 服务器（坚果云 / Nextcloud / Alist / NAS 等）与定时备份策略；
 * 2. 一键执行全量备份、增量备份、或扫描远端备份列表（异机灾备恢复）；
 * 3. 在备份历史中选择任意全量或增量节点，通过原生 `<dialog>` 确认并回溯链式恢复。
 */
import { computed, nextTick, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { onBeforeRouteLeave } from 'vue-router'

import {
  previewRestore,
  type RestorePreview,
  deleteWebDavBackup,
  downloadLocalSnapshot,
  exportRecoveryBundle,
  fetchBackupStatus,
  restoreWebDavBackup,
  runWebDavBackup,
  syncRemoteBackups,
  testWebDavConnection,
  updateWebDavConfig,
  verifyWebDavBackup,
  type BackupMode,
  type BackupRecord,
  type BackupStatusSummary,
} from '../../api/backup'
import { fetchDeployment, type DeploymentInfo } from '../../api/system'
import BackupActivity from '../../components/backup/BackupActivity.vue'
import { formatBytes, formatTime } from '../../components/backup/format'
import ContentPage from '../../components/ContentPage.vue'
import Pagination from '../../components/Pagination.vue'
import PageState from '../../components/PageState.vue'
import SelectField, { type SelectOption } from '../../components/SelectField.vue'
import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
import { useToast } from '../../composables/useToast'

const toast = useToast()
const dialog = useDialog()

const loading = ref(true)
const error = ref<string | null>(null)
const summary = ref<BackupStatusSummary | null>(null)
const deployment = ref<DeploymentInfo | null>(null)
const activity = ref<'webdav' | 'deployment' | 'restores'>('webdav')
const checks = computed(() => new Map((summary.value?.integrity_checks ?? []).map(check => [check.backup_id, check])))
const views = [
  { id: 'webdav', name: 'WebDAV 归档' },
  { id: 'deployment', name: '本机快照' },
  { id: 'restores', name: '恢复记录' },
] as const

const refreshing = ref(false)
const saving = ref(false)
const saveButton = ref<HTMLButtonElement | null>(null)
useSaveShortcut(saveButton)
const saveFailed = ref(false)
const testing = ref(false)
const runningMode = ref<BackupMode | null>(null)
const syncing = ref(false)
const verifyingId = ref<string | null>(null)
const deletingId = ref<string | null>(null)
const configDirty = ref(false)
let hydrating = false

const form = reactive({
  enabled: false,
  url: '',
  username: '',
  password: '',
  has_password: false,
  remote_dir: '/qingci-backup',
  auto_interval_hours: 24,
  preferred_hour: null as number | null,
  auto_mode: 'incremental' as BackupMode,
  full_every_n: 7,
  retention_count: 14,
  include_uploads: true,
  verify_tls: true,
})

const preferredHourOptions: SelectOption[] = [
  { value: -1, label: '不指定（按间隔）', hint: '随上次备份顺延' },
  ...Array.from({ length: 24 }, (_, h) => ({
    value: h,
    label: `${String(h).padStart(2, '0')}:00`,
    ...(h === 3 ? { hint: '错峰推荐' } : {}),
  })),
]

const exportingLocal = ref(false)
async function handleLocalExport(): Promise<void> {
  if (exportingLocal.value) return
  exportingLocal.value = true
  try {
    const filename = await downloadLocalSnapshot(form.include_uploads)
    toast.success(`快照已导出：${filename}`)
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '本地快照导出失败')
  } finally {
    exportingLocal.value = false
  }
}

const intervalOptions: SelectOption[] = [
  { value: 0, label: '仅手动备份', hint: '不自动执行' },
  { value: 6, label: '每 6 小时' },
  { value: 12, label: '每 12 小时' },
  { value: 24, label: '每天（24 小时）', hint: '推荐' },
  { value: 72, label: '每 3 天（72 小时）' },
  { value: 168, label: '每周（168 小时）' },
]

const autoModeOptions: SelectOption[] = [
  { value: 'incremental', label: '智能增量备份', hint: '省空间，定期自动全量' },
  { value: 'full', label: '每次全量备份', hint: '独立完整归档' },
]

// ---------------- 恢复模态框 ----------------
const restoreDialogRef = ref<HTMLDialogElement | null>(null)
const restoreTarget = ref<BackupRecord | null>(null)
const restoreDb = ref(true)
const preserveSecurity = ref(false)
const restoreUploads = ref(true)
const restoring = ref(false)

// ---------------- 灾备密钥导出模态框 ----------------
const recoveryDialogRef = ref<HTMLDialogElement | null>(null)
const recoveryPassword = ref('')
const recoveryExporting = ref(false)

function openRecoveryDialog(): void {
  recoveryPassword.value = ''
  recoveryDialogRef.value?.showModal()
}

async function submitRecoveryExport(): Promise<void> {
  if (!recoveryPassword.value) {
    toast.error('请输入当前管理员密码进行身份确认')
    return
  }
  recoveryExporting.value = true
  try {
    const bundle = await exportRecoveryBundle(recoveryPassword.value)
    const blob = new Blob([JSON.stringify(bundle, null, 2)], { type: 'application/json;charset=utf-8' })
    const url = URL.createObjectURL(blob)
    const a = document.createElement('a')
    a.href = url
    a.download = `qingci-recovery-keys-${new Date().toISOString().slice(0, 10)}.json`
    document.body.appendChild(a)
    a.click()
    a.remove()
    URL.revokeObjectURL(url)
    recoveryPassword.value = ''
    recoveryDialogRef.value?.close()
    toast.success('灾备密钥包已下载，请立即转存至离线密码管理器')
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '导出密钥失败')
  } finally {
    recoveryExporting.value = false
  }
}

const records = computed(() => summary.value?.records ?? [])
/** 「测试连接」使用当前表单的 URL；「同步/执行备份」必须基于服务端已保存的配置。 */
const historyFilter = ref('all')
const keyword = ref('')
const page = ref(1)
const pageSize = 10
const filtered = computed(() => {
  const term = keyword.value.trim().toLowerCase()
  return records.value.filter(rec =>
    (historyFilter.value === 'all' || rec.mode === historyFilter.value || rec.status === historyFilter.value ||
      (historyFilter.value === 'failed' && checks.value.get(rec.backup_id)?.passed === false)) &&
    [rec.backup_id, rec.filename, rec.error_message].some(value => value?.toLowerCase().includes(term)))
})
watch([keyword, historyFilter], () => { page.value = 1 })
const pageCount = computed(() => Math.ceil(filtered.value.length / pageSize))
watch(pageCount, count => { page.value = Math.max(1, Math.min(page.value, count)) })
const visibleRecords = computed(() => filtered.value.slice((page.value - 1) * pageSize, page.value * pageSize))
const syncErrors = ref<string[]>([])
const preview = ref<RestorePreview | null>(null)
const restoreError = ref('')
const acknowledged = ref(false)
let previewRequest = 0
watch([restoreDb, restoreUploads, preserveSecurity], () => {
  acknowledged.value = false
  if (preview.value) restoreError.value = ''
})
const restoreTableCount = computed(() => (preview.value?.tables ?? 0) -
  (preserveSecurity.value ? preview.value?.security_tables?.length ?? 0 : 0))
const canRestore = computed(() => Boolean(preview.value && !restoring.value && acknowledged.value &&
  ((restoreDb.value && restoreTableCount.value > 0) || (restoreUploads.value && preview.value.uploads))))

const formHasUrl = computed(() => form.url.trim().length > 0)
const savedHasUrl = computed(() => Boolean(summary.value?.config.url?.trim()))
const isBusy = computed(
  () =>
    saving.value ||
    refreshing.value ||
    testing.value ||
    runningMode.value !== null ||
    verifyingId.value !== null ||
    exportingLocal.value ||
    syncing.value ||
    restoring.value ||
    deletingId.value !== null,
)

function triggerLabel(trigger: string): string {
  if (trigger === 'auto') return '定时'
  if (trigger === 'synced') return '远端同步'
  return '手动'
}

function applyConfigToForm(data: BackupStatusSummary): void {
  hydrating = true
  try {
    const c = data.config
    form.enabled = c.enabled
    form.url = c.url
    form.username = c.username
    form.password = ''
    form.has_password = c.has_password
    form.remote_dir = c.remote_dir || '/qingci-backup'
    form.auto_interval_hours = c.auto_interval_hours
    form.preferred_hour = c.preferred_hour ?? null
    form.auto_mode = c.auto_mode
    form.full_every_n = c.full_every_n
    form.retention_count = c.retention_count
    form.include_uploads = c.include_uploads
    form.verify_tls = c.verify_tls
    configDirty.value = false
  } finally {
    hydrating = false
  }
}

async function load(options: { silent?: boolean; keepForm?: boolean } = {}): Promise<void> {
  const { silent = false, keepForm = false } = options
  if (!silent) loading.value = true
  else refreshing.value = true
  error.value = null
  try {
    const [data, local] = await Promise.all([fetchBackupStatus(), fetchDeployment().catch(() => null)])
    deployment.value = local
    summary.value = data
    if (!keepForm && (!configDirty.value || saving.value)) {
      applyConfigToForm(data)
    }
  } catch (err) {
    const msg = err instanceof Error ? err.message : '加载 WebDAV 备份状态失败'
    if (silent || summary.value) {
      toast.error(msg)
    } else {
      error.value = msg
    }
  } finally {
    loading.value = false
    refreshing.value = false
  }
}

async function saveConfig(): Promise<void> {
  if (isBusy.value) return
  saveFailed.value = false
  saving.value = true
  try {
    const saved = await updateWebDavConfig({
      enabled: form.enabled,
      url: form.url.trim(),
      username: form.username.trim(),
      password: form.password ? form.password : undefined,
      remote_dir: form.remote_dir.trim() || '/qingci-backup',
      auto_interval_hours: form.auto_interval_hours,
      preferred_hour: form.preferred_hour,
      auto_mode: form.auto_mode,
      full_every_n: form.full_every_n,
      retention_count: form.retention_count,
      include_uploads: form.include_uploads,
      verify_tls: form.verify_tls,
    })
    if (summary.value) {
      summary.value.config = saved
      applyConfigToForm(summary.value)
    }
    toast.success('WebDAV 备份配置已保存')
    await load({ silent: true, keepForm: false })
  } catch (err) {
    saveFailed.value = true
    toast.error(err instanceof Error ? err.message : '保存配置失败')
  } finally {
    saving.value = false
  }
}

async function confirmDirtyConfigIfNeeded(actionLabel: string): Promise<boolean> {
  if (!configDirty.value) return true
  return dialog.confirm({
    title: 'WebDAV 配置尚未保存',
    message: `表单中的配置修改尚未保存，「${actionLabel}」将沿用上次已保存的服务器配置执行，是否继续？`,
    confirmText: '继续执行',
    cancelText: '先去保存',
  })
}

async function handleTestConnection(): Promise<void> {
  testing.value = true
  try {
    const res = await testWebDavConnection({
      url: form.url.trim(),
      username: form.username.trim(),
      password: form.password || undefined,
      remote_dir: form.remote_dir.trim() || '/qingci-backup',
      verify_tls: form.verify_tls,
    })
    toast.success(`连接成功！远端目录已有 ${res.remote_backup_files} 个文件`)
  } catch (err) {
    toast.error(err instanceof Error ? err.message : 'WebDAV 连接测试失败')
  } finally {
    testing.value = false
  }
}

async function handleRunBackup(mode: BackupMode): Promise<void> {
  const modeLabel = mode === 'full' ? '全量备份' : '增量备份'
  if (!(await confirmDirtyConfigIfNeeded(modeLabel))) return
  runningMode.value = mode
  try {
    const res = await runWebDavBackup(mode)
    const rec = res.record
    const modeText = rec.mode === 'full' ? '全量备份' : '增量备份'
    const fallbackNote = res.fallback_to_full ? '（已更新全量基线）' : ''
    const prunedNote = res.pruned_count > 0 ? `，清理 ${res.pruned_count} 个过期旧包` : ''
    toast.success(res.skipped
      ? `未发现变更，已沿用上次备份${prunedNote}`
      : `${modeText}完成${fallbackNote}，${formatBytes(rec.size_bytes)}，变更表 ${rec.db_tables_changed}/${rec.db_tables_total}，变更文件 ${rec.files_changed}${prunedNote}`)
    if (res.prune_warning) toast.error('旧备份清理未完成，请核对远端备份链或查看服务日志')
    activity.value = 'webdav'
    await load({ silent: true, keepForm: configDirty.value })
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '执行备份失败')
    await load({ silent: true, keepForm: configDirty.value })
  } finally {
    runningMode.value = null
  }
}

async function handleVerify(rec: BackupRecord): Promise<void> {
  if (isBusy.value || !(await confirmDirtyConfigIfNeeded('校验备份'))) return
  verifyingId.value = rec.backup_id
  try {
    const result = await verifyWebDavBackup(rec.backup_id)
    if (result.credentials_readable) {
      toast.success(`已核对 ${result.chain_length} 个归档包，${result.tables} 张表、${result.files} 个文件校验通过`)
    } else {
      toast.error('归档完整，但本站无法读取部分凭据。恢复前请核对旧密钥。')
    }
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '备份校验未完成')
  } finally {
    verifyingId.value = null
    await load({ silent: true, keepForm: true })
  }
}

async function handleSyncRemote(): Promise<void> {
  if (!(await confirmDirtyConfigIfNeeded('同步远端'))) return
  syncErrors.value = []
  syncing.value = true
  try {
    const res = await syncRemoteBackups()
    activity.value = 'webdav'
    syncErrors.value = res.errors
    if (res.errors.length > 0) {
      toast.error(`同步完成（导入 ${res.imported} 条），但有 ${res.errors.length} 个文件解析失败`)
    } else {
      toast.success(
        `远端扫描完成：共 ${res.remote_total} 个文件，新导入 ${res.imported} 条，跳过已存在 ${res.skipped} 条`,
      )
    }
    await load({ silent: true, keepForm: configDirty.value })
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '同步远端备份失败')
  } finally {
    syncing.value = false
  }
}

async function openRestoreDialog(rec: BackupRecord) {
  const request = ++previewRequest
  preview.value = null
  restoreError.value = ''
  acknowledged.value = false
  restoreTarget.value = rec
  restoreDb.value = true
  preserveSecurity.value = false
  restoreUploads.value = false
  await nextTick()
  if (!restoreDialogRef.value?.open) restoreDialogRef.value?.showModal()
  try {
    const result = await previewRestore(rec.backup_id)
    if (request !== previewRequest) return
    preview.value = result
    restoreDb.value = result.tables > 0
    restoreUploads.value = Boolean(result.uploads)
  } catch (err) {
    if (request === previewRequest) restoreError.value = err instanceof Error ? err.message : '无法预览恢复范围'
  }
}

function closeRestoreDialog(): void {
  if (restoring.value) return
  previewRequest++
  restoreDialogRef.value?.close()
  restoreTarget.value = null
}

function onRestoreBackdropClick(event: MouseEvent): void {
  if (event.target === restoreDialogRef.value) {
    closeRestoreDialog()
  }
}

async function confirmRestore(): Promise<void> {
  const target = restoreTarget.value
  if (!target || !canRestore.value || isBusy.value) return
  restoreError.value = ''
  if (!restoreDb.value && !restoreUploads.value) {
    toast.error('请至少勾选「恢复数据库」或「恢复上传文件」')
    return
  }
  restoring.value = true
  try {
    const res = await restoreWebDavBackup(target.backup_id, {
      restore_db: restoreDb.value,
      restore_uploads: restoreUploads.value,
      preserve_security: restoreDb.value && preserveSecurity.value,
    })
    restoreDialogRef.value?.close()
    restoreTarget.value = null
    toast.success(
      `恢复成功（回溯 ${res.chain_length} 个包）：还原 ${res.restored_tables} 张表（${res.restored_rows} 行）、${res.restored_files} 个文件`,
    )
    await load({ silent: true, keepForm: configDirty.value })
  } catch (err) {
    restoreError.value = err instanceof Error ? err.message : '恢复备份失败'
    acknowledged.value = false
    await load({ silent: true, keepForm: true })
  } finally {
    restoring.value = false
  }
}

async function handleDelete(rec: BackupRecord): Promise<void> {
  const cascade = rec.dependents_count > 0
  const confirmed = await dialog.confirm({
    title: cascade ? '级联删除备份链？' : '删除此备份？',
    message: cascade
      ? `备份 ${rec.backup_id} 被 ${rec.dependents_count} 条后续增量备份依赖。确认后将同时删除该记录及其所有依赖增量，并移除 WebDAV 远端归档文件。`
      : `确认删除备份 ${rec.backup_id} 及其对应的 WebDAV 远端归档文件？此操作不可撤销。`,
    confirmText: cascade ? '级联删除' : '确认删除',
    cancelText: '取消',
    tone: 'danger',
  })
  if (!confirmed) return

  deletingId.value = rec.backup_id
  try {
    const res = await deleteWebDavBackup(rec.backup_id, { cascade, delete_remote: true })
    toast.success(`已删除 ${res.deleted_count} 条备份记录`)
    await load({ silent: true, keepForm: configDirty.value })
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '删除备份失败')
  } finally {
    deletingId.value = null
  }
}

function beforeUnload(event: BeforeUnloadEvent): void {
  if (!configDirty.value && !isBusy.value) return
  event.preventDefault()
  event.returnValue = ''
}

watch(
  form,
  () => {
    if (!hydrating && !loading.value) {
      configDirty.value = true
      saveFailed.value = false
    }
  },
  { flush: 'sync' },
)

onMounted(() => {
  setPageMeta({ title: 'WebDAV 备份' })
  window.addEventListener('beforeunload', beforeUnload)
  void load()
})

onUnmounted(() => {
  window.removeEventListener('beforeunload', beforeUnload)
})

onBeforeRouteLeave(async () => {
  if (isBusy.value) {
    toast.error('操作正在进行，请等待完成后离开')
    return false
  }
  if (!configDirty.value) return true
  return dialog.confirm({
    title: 'WebDAV 配置尚未保存',
    message: '离开后未保存的配置修改将会丢失。',
    tone: 'danger',
    confirmText: '放弃并离开',
    cancelText: '留在此页',
  })
})
</script>

<template>
  <ContentPage area="admin">

    <div class="head">
      <div>
        <h1 class="title">WebDAV 备份与恢复</h1>
      </div>
      <div class="head__actions">
        <button
          class="button button--sm"
          type="button"
          :disabled="isBusy || !savedHasUrl"
          @click="handleSyncRemote"
        >
          {{ syncing ? '同步中…' : '同步远端' }}
        </button>
        <button
          class="button button--sm"
          type="button"
          :disabled="isBusy"
          @click="handleLocalExport"
        >
          {{ exportingLocal ? '打包导出中…' : '本地导出快照' }}
        </button>
        <button
          class="button button--sm"
          type="button"
          :disabled="isBusy || !savedHasUrl"
          @click="handleRunBackup('full')"
        >
          {{ runningMode === 'full' ? '全量备份中…' : '全量备份' }}
        </button>
        <button
          class="button button--sm button--primary"
          type="button"
          :disabled="isBusy || !savedHasUrl"
          @click="handleRunBackup('incremental')"
        >
          {{ runningMode === 'incremental' ? '增量备份中…' : '增量备份' }}
        </button>
      </div>
    </div>

    <PageState v-if="loading" kind="loading" title="正在加载备份配置与历史" />
    <PageState
      v-else-if="error && !summary"
      kind="error"
      title="加载失败"
      :description="error"
      action-label="重试"
      @action="load()"
    />

    <template v-else-if="summary">
      <!-- 汇总指标 -->
      <section class="stats-grid" aria-label="备份概览">
        <div class="stat-card">
          <span class="stat-card__label">WebDAV 归档记录</span>
          <strong class="stat-card__value">{{ summary.total_backups }}</strong>
        </div>
        <div class="stat-card">
          <span class="stat-card__label">归档记录总大小</span>
          <strong class="stat-card__value">{{ formatBytes(summary.total_bytes) }}</strong>
        </div>
        <div class="stat-card">
          <span class="stat-card__label">最近创建归档</span>
          <strong class="stat-card__value stat-card__value--sm">
            {{ formatTime(summary.latest_backup?.created_at) }}
          </strong>
        </div>
        <div class="stat-card">
          <span class="stat-card__label">定时自动备份</span>
          <strong class="stat-card__value stat-card__value--sm">
            {{
              summary.config.enabled && summary.config.auto_interval_hours > 0
                ? `每 ${summary.config.auto_interval_hours} 小时`
                : '未启用'
            }}
          </strong>
        </div>
      </section>

      <p v-if="summary.config.last_error" class="alert alert--error">
        最近一次备份失败：{{ summary.config.last_error }}
      </p>

      <!-- All-in-One 密钥灾备提示 -->
      <section class="panel recovery-banner" aria-label="密钥灾备提醒">
        <div class="recovery-banner__body">
          <strong>换机前请单独保存密钥</strong>
          <p class="panel__desc">WebDAV 备份不含 FERNET_KEY。恢复 TOTP、SSH 凭据和证书私钥需要旧站密钥。</p>
        </div>
        <button class="button button--sm" type="button" @click="openRecoveryDialog">
          导出密钥灾备包
        </button>
      </section>

      <dialog ref="recoveryDialogRef" class="recovery-dialog">
        <form @submit.prevent="submitRecoveryExport">
          <h3>导出密钥灾备包（含 FERNET_KEY）</h3>
          <p class="panel__desc">
            该文件包含用于解密数据库敏感凭据的核心密钥，请仅在可信设备导出并存放于离线密码管理器，切勿上传至网盘或代码仓库。
          </p>
          <label class="field" style="margin: 0.9rem 0;">
            <span class="field__label">验证当前管理员密码</span>
            <input
              v-model="recoveryPassword"
              class="field__input"
              type="password"
              autocomplete="current-password"
              placeholder="请输入管理员登录密码"
              required
            />
          </label>
          <div class="recovery-dialog__actions">
            <button class="button button--sm" type="button" @click="recoveryDialogRef?.close()">取消</button>
            <button class="button button--sm button--primary" type="submit" :disabled="recoveryExporting">
              {{ recoveryExporting ? '验证并导出…' : '验证并下载 JSON' }}
            </button>
          </div>
        </form>
      </dialog>

      <!-- WebDAV 连接与策略配置 -->
      <details class="panel backup-policy" :open="!savedHasUrl || Boolean(summary.config.last_error)">
        <summary>
          <strong>WebDAV 连接与定时策略</strong>
          <span role="status" :class="{ 'dirty-tag': configDirty }">
            {{ saving ? '保存中…' : saveFailed ? '保存失败，请重试' : configDirty ? '未保存' : savedHasUrl ? '已配置' : '待配置' }}
          </span>
        </summary>
        <form :inert="saving" @submit.prevent="saveConfig">
          <div class="panel__head">
            <p class="panel__desc">支持标准 WebDAV 服务。密码加密保存，留空可沿用原密码。</p>
            <div class="panel__actions">
              <button
                class="button button--sm"
                type="button"
                :disabled="isBusy || !formHasUrl"
                @click="handleTestConnection"
              >
                {{ testing ? '测试中…' : '测试连接' }}
              </button>
              <button
                class="button button--sm button--primary"
                ref="saveButton" title="保存配置（Ctrl / ⌘ + S）" aria-keyshortcuts="Control+s Meta+s"
                type="submit"
                :disabled="isBusy || !configDirty"
              >
                {{ saving ? '保存中…' : '保存配置' }}
              </button>
            </div>
          </div>

          <div class="form-grid">
            <label class="field field--wide">
              <span class="field__label">WebDAV 服务地址</span>
              <input
                v-model="form.url"
                class="field__input"
                type="url"
                placeholder="例如 https://dav.jianguoyun.com/dav 或 https://nas.example.com/dav"
              />
            </label>

            <label class="field">
              <span class="field__label">远端备份子目录</span>
              <input
                v-model="form.remote_dir"
                class="field__input"
                type="text"
                placeholder="/qingci-backup"
              />
            </label>

            <label class="field">
              <span class="field__label">用户名</span>
              <input
                v-model="form.username"
                class="field__input"
                type="text"
                autocomplete="username"
                placeholder="WebDAV 账号（匿名可留空）"
              />
            </label>

            <label class="field">
              <span class="field__label">
                密码 / 应用授权码
                <span v-if="form.has_password" class="badge badge--muted">已加密保存</span>
              </span>
              <input
                v-model="form.password"
                class="field__input"
                type="password"
                autocomplete="new-password"
                :placeholder="form.has_password ? '留空表示保持现有密码不变' : '输入 WebDAV 密码或应用密码'"
              />
            </label>

            <div class="field">
              <span class="field__label">自动备份周期</span>
              <SelectField
                :model-value="form.auto_interval_hours"
                :options="intervalOptions"
                @update:model-value="form.auto_interval_hours = Number($event ?? 0)"
              />
            </div>

            <div class="field">
              <span class="field__label">优先执行时段（错峰）</span>
              <SelectField
                :model-value="form.preferred_hour ?? -1"
                :options="preferredHourOptions"
                @update:model-value="form.preferred_hour = Number($event) < 0 ? null : Number($event)"
              />
            </div>

            <div class="field">
              <span class="field__label">自动备份模式</span>
              <SelectField
                :model-value="form.auto_mode"
                :options="autoModeOptions"
                @update:model-value="form.auto_mode = ($event as BackupMode) || 'incremental'"
              />
            </div>

            <label class="field">
              <span class="field__label">每连续增量 N 次自动切全量</span>
              <input
                v-model.number="form.full_every_n"
                class="field__input"
                type="number"
                min="1"
                max="100"
              />
            </label>

            <label class="field">
              <span class="field__label">保留备份数量（超出自动清理旧链）</span>
              <input
                v-model.number="form.retention_count"
                class="field__input"
                type="number"
                min="1"
                max="200"
              />
            </label>
          </div>

          <div class="checks">
            <label class="check">
              <input v-model="form.enabled" type="checkbox" />
              <span>启用后台定时自动备份</span>
            </label>
            <label class="check">
              <input v-model="form.include_uploads" type="checkbox" />
              <span>备份上传文件目录（<code>uploads/</code>）</span>
            </label>
            <label class="check">
              <input v-model="form.verify_tls" type="checkbox" />
              <span>校验 HTTPS 证书（自签名 NAS 可关闭）</span>
            </label>
          </div>
        </form>
      </details>

      <!-- 备份历史列表 -->
      <section class="panel">
        <div class="panel__head">
          <div class="panel__actions" role="group" aria-label="备份历史">
            <button v-for="view in views" :key="view.id" type="button" class="button button--sm"
              :class="{ 'button--primary': activity === view.id }" :aria-pressed="activity === view.id"
              @click="activity = view.id">{{ view.name }}</button>
          </div>
          <button class="link" type="button" :disabled="isBusy" @click="load({ silent: true, keepForm: true })">{{ refreshing ? '刷新中…' : '刷新历史' }}</button>
        </div>
        <BackupActivity v-if="activity !== 'webdav'" :view="activity" :deployment="deployment" :restores="summary.restore_history ?? []" />
        <template v-else>
        <p class="panel__desc">
          增量备份只上传变更内容，无变化时沿用上次归档。校验将下载整条备份链，核对恢复内容，全程不会覆盖站点。
          <template v-if="summary.config.last_backup_at">最近完成检查 {{ formatTime(summary.config.last_backup_at) }}</template>
        </p>
        <details v-if="syncErrors.length" class="sync-errors">
          <summary>同步失败 {{ syncErrors.length }} 项</summary>
          <p v-for="(reason, i) in syncErrors" :key="i">{{ reason }}</p>
        </details>
        <div v-if="records.length" class="history-tools">
          <input v-model="keyword" type="search" class="field__input" aria-label="搜索备份" placeholder="节点编号、文件名或错误信息" />
          <SelectField v-model="historyFilter" :options="[
            { label: '全部记录', value: 'all' }, { label: '全量', value: 'full' },
            { label: '增量', value: 'incremental' }, { label: '失败', value: 'failed' }
          ]" />
          <span aria-live="polite">{{ filtered.length }} 条</span>
        </div>
        <div v-if="!records.length" class="empty">
          暂无备份记录。配置好 WebDAV 后，点击右上角「全量备份」创建首个基线，或点「同步远端」拉取已有云端备份。
        </div>

        <div v-else-if="!filtered.length" class="empty">没有匹配的备份
          <button class="link" type="button" @click="keyword = ''; historyFilter = 'all'">清除筛选</button>
        </div>
        <div v-else class="record-list">
          <article
            v-for="rec in visibleRecords"
            :key="rec.backup_id"
            class="record-item"
            :class="{ 'is-failed': rec.status !== 'success' || checks.get(rec.backup_id)?.passed === false }"
          >
            <div class="record-item__main">
              <div class="record-item__top">
                <span
                  class="badge"
                  :class="rec.mode === 'full' ? 'badge--full' : 'badge--inc'"
                >
                  {{ rec.mode === 'full' ? '全量' : `增量 #${rec.chain_depth}` }}
                </span>
                <span class="badge badge--muted">{{ triggerLabel(rec.trigger) }}</span>
                <span v-if="rec.status !== 'success'" class="badge badge--danger">失败</span>
                <span v-else-if="checks.get(rec.backup_id)?.passed" class="badge badge--full">已校验</span>
                <span v-else-if="checks.has(rec.backup_id)" class="badge badge--danger">校验失败</span>
                <span v-else class="badge badge--muted">待校验</span>
                <code class="record-item__id">{{ rec.backup_id }}</code>
              </div>

              <div class="record-item__meta">
                <span>{{ formatTime(rec.created_at) }}</span>
                <span>大小 {{ formatBytes(rec.size_bytes) }}</span>
                <span v-if="checks.has(rec.backup_id)">最近校验 {{ formatTime(checks.get(rec.backup_id)?.at) }}</span>
                <span v-if="rec.status === 'success'">
                  表 {{ rec.db_tables_changed }}/{{ rec.db_tables_total }}
                </span>
                <span v-if="rec.status === 'success'">
                  文件 +{{ rec.files_changed }}
                  <template v-if="rec.files_deleted > 0"> / -{{ rec.files_deleted }}</template>
                  （共 {{ rec.files_total }}）
                </span>
                <span v-if="rec.parent_backup_id" class="record-item__chain">
                  基于 <code>{{ rec.parent_backup_id }}</code>
                </span>
                <span v-if="rec.dependents_count > 0" class="record-item__dep">
                  被 {{ rec.dependents_count }} 条增量依赖
                </span>
              </div>

              <p v-if="rec.error_message" class="record-item__err">
                {{ rec.error_message }}
              </p>
              <p v-if="checks.get(rec.backup_id)?.credentials_readable === false" class="record-item__err">
                上次校验时部分凭据无法读取。请核对旧密钥，或在恢复时保留本站账号与凭据。
              </p>
            </div>

            <div class="record-item__ops">
              <button v-if="rec.status === 'success'" class="link" type="button"
                :disabled="isBusy || !savedHasUrl" @click="handleVerify(rec)">
                {{ verifyingId === rec.backup_id ? '校验中…' : '校验' }}
              </button>
              <button
                v-if="rec.status === 'success'"
                class="button button--sm"
                type="button"
                :disabled="isBusy"
                @click="openRestoreDialog(rec)"
              >
                恢复
              </button>
              <button
                class="link link--danger"
                type="button"
                :disabled="isBusy || deletingId === rec.backup_id"
                @click="handleDelete(rec)"
              >
                {{ deletingId === rec.backup_id ? '删除中…' : '删除' }}
              </button>
            </div>
          </article>
        </div>
        <Pagination :page="page" :total-pages="pageCount" @change="page = $event" />
        </template>
      </section>
    </template>

    <!-- 原生 <dialog> 恢复确认弹窗 -->
    <dialog
      ref="restoreDialogRef"
      class="restore-dialog"
      aria-labelledby="restore-title"
      @click="onRestoreBackdropClick"
      @cancel.prevent="closeRestoreDialog"
    >
      <div v-if="restoreTarget" class="restore-dialog__body">
        <p v-if="configDirty" class="restore-dialog__desc">本次恢复使用已保存的 WebDAV 配置，当前表单的改动尚未生效。</p>
        <h3 id="restore-title" class="restore-dialog__title">确认恢复到此备份节点？</h3>
        <p class="restore-dialog__desc">
          目标节点：<code>{{ restoreTarget.backup_id }}</code>
          （{{ restoreTarget.mode === 'full' ? '全量备份' : `增量备份，将自动回溯 ${restoreTarget.chain_depth} 个归档包` }}，创建于
          {{ formatTime(restoreTarget.created_at) }}）
        </p>

        <div class="restore-dialog__warn">
          恢复操作会<strong>覆盖当前站点数据</strong>，但会保留当前的 WebDAV 连接配置与备份历史记录。建议恢复前先执行一次增量备份留底。
        </div>

        <p v-if="restoreError" role="alert" class="restore-dialog__desc">{{ restoreError }}
          <button type="button" class="link" @click="openRestoreDialog(restoreTarget)">重新检查</button>
        </p>
        <p v-else-if="!preview" role="status">正在检查本地备份清单…</p>
        <div v-if="preview" class="restore-dialog__checks">
          <details><summary>恢复链 · {{ preview.chain.length }} 个包</summary>{{ preview.chain.join(' → ') }}</details>
          <p v-if="preview.preserved_tables.length">保留当前新增表：{{ preview.preserved_tables.join('、') }}</p>
          <p v-if="preview.skipped_tables.length">跳过旧表：{{ preview.skipped_tables.join('、') }}</p>
          <label class="check">
            <input v-model="restoreDb" type="checkbox" :disabled="restoring || !preview.tables" />
            <span>覆盖 {{ restoreTableCount }} 张业务表{{ preserveSecurity ? '' : '（含账号和站点配置）' }}</span>
          </label>
          <template v-if="restoreDb && preview.security_tables?.length">
            <label class="check">
              <input v-model="preserveSecurity" type="checkbox" :disabled="restoring" />
              <span>保留本站账号与凭据（旧密钥丢失时使用）</span>
            </label>
            <p class="panel__desc" v-if="!preserveSecurity">
              WebDAV 不备份 FERNET_KEY。若本站无法解密 TOTP 等凭据，恢复会在覆盖数据前停止。
            </p>
            <details v-else>
              <summary>保留登录方式、证书、DNS、SSH、告警和运行设置</summary>
              {{ preview.security_tables.join('、') }}
            </details>
          </template>
          <label class="check">
            <input v-model="restoreUploads" type="checkbox" :disabled="restoring || !preview.uploads" />
            <span v-if="preview.uploads">同步上传目录，预计新增 {{ preview.uploads.add }}、覆盖 {{ preview.uploads.replace }}、移除 {{ preview.uploads.remove }} 个文件</span>
            <span v-else>此节点没有上传文件快照，保留当前目录</span>
          </label>
          <label class="check">
            <input v-model="acknowledged" type="checkbox" :disabled="restoring" />
            <span>已核对以上范围，确认覆盖选中的数据</span>
          </label>
        </div>

        <div class="restore-dialog__actions">
          <button
            autofocus
            class="button button--sm"
            type="button"
            :disabled="restoring"
            @click="closeRestoreDialog"
          >
            取消
          </button>
          <button
            class="button button--sm button--danger"
            type="button"
            :disabled="!canRestore || isBusy"
            @click="confirmRestore"
          >
            {{ restoring ? '正在下载并恢复…' : '确认覆盖并恢复' }}
          </button>
        </div>
      </div>
    </dialog>
  </ContentPage>
</template>

<style scoped>
.history-tools { display: flex; align-items: center; gap: .75rem; flex-wrap: wrap; margin-block: 1rem; font-size: var(--text-sm); }
.history-tools .field__input { width: min(100%, 18rem); }
.sync-errors, .restore-dialog__checks { font-size: var(--text-sm); overflow-wrap: anywhere; }
.restore-dialog__checks p { margin: 0; }
summary { cursor: pointer; }

.head {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-end;
  justify-content: space-between;
  gap: 1rem;
  margin-bottom: 1.4rem;
}

.title {
  margin: 0;
  font-size: var(--text-xl);
  font-weight: 600;
}

.subtitle {
  margin: 0.35rem 0 0;
  font-size: var(--text-sm);
  color: var(--color-text-muted);
}

.head__actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
}

.stats-grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 0.85rem;
  margin-bottom: 1.25rem;
}

.stat-card {
  display: flex;
  flex-direction: column;
  gap: 0.35rem;
  padding: 0.95rem 1.1rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-md);
  background: var(--color-glass-card);
  backdrop-filter: blur(12px);
}

.stat-card__label {
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}

.stat-card__value {
  font-size: 1.2rem;
  font-weight: 600;
  color: var(--color-text);
  font-variant-numeric: tabular-nums;
}

.stat-card__value--sm {
  font-size: 0.95rem;
}

.alert {
  margin: 0 0 1.2rem;
  padding: 0.75rem 1rem;
  border-radius: var(--radius-sm);
  font-size: var(--text-sm);
}

.alert--error {
  border: 1px solid color-mix(in srgb, var(--color-danger, #ef4444) 45%, transparent);
  background: color-mix(in srgb, var(--color-danger, #ef4444) 12%, transparent);
  color: var(--color-text);
}
.recovery-banner {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.85rem;
  border-color: rgba(232, 205, 149, 0.35);
  background: rgba(232, 205, 149, 0.08);
}
.recovery-banner__body {
  flex: 1;
  min-width: min(16rem, 100%);
}
.recovery-dialog {
  width: min(30rem, 92vw);
  padding: 1.15rem 1.25rem;
  border-radius: var(--radius-md);
  border: 1px solid var(--color-border);
  background: var(--color-surface);
  color: var(--color-text);
}
.recovery-dialog::backdrop {
  background: rgba(8, 10, 16, 0.65);
  backdrop-filter: blur(4px);
}
.recovery-dialog h3 {
  margin: 0 0 0.45rem;
  font-size: var(--text-base);
}
.recovery-dialog__actions {
  display: flex;
  justify-content: flex-end;
  gap: 0.5rem;
}

.panel {
  margin-bottom: 1.4rem;
  padding: 1.35rem 1.45rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-lg);
  background: var(--color-glass-card);
  backdrop-filter: blur(14px);
}

.backup-policy summary { line-height: 1.8; }
.backup-policy summary span { margin-left: .6rem; color: var(--color-text-muted); font-size: var(--text-sm); }
.backup-policy form { margin-top: 1.2rem; }
.panel__head {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  justify-content: space-between;
  gap: 0.85rem;
  margin-bottom: 1.15rem;
}

.panel__title {
  margin: 0;
  font-size: var(--text-base);
  font-weight: 600;
}

.panel__desc {
  margin: 0.3rem 0 0;
  font-size: var(--text-xs);
  color: var(--color-text-muted);
  line-height: 1.55;
}

.panel__actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
}

.form-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 0.95rem 1.1rem;
}

.field {
  display: flex;
  flex-direction: column;
  gap: 0.38rem;
}

.field--wide {
  grid-column: 1 / -1;
}

.field__label {
  display: inline-flex;
  align-items: center;
  gap: 0.45rem;
  font-size: var(--text-xs);
  color: var(--color-text-muted);
}

.field__input {
  width: 100%;
  padding: 0.56rem 0.78rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-surface-input, rgba(255, 255, 255, 0.04));
  color: var(--color-text);
  font-size: var(--text-sm);
}

.field__input:focus {
  outline: none;
  border-color: var(--color-accent);
}

.checks {
  display: flex;
  flex-wrap: wrap;
  gap: 0.85rem 1.5rem;
  margin-top: 1.15rem;
  padding-top: 1rem;
  border-top: 1px solid var(--color-border-soft);
}

.check {
  display: inline-flex;
  align-items: center;
  gap: 0.45rem;
  font-size: var(--text-sm);
  color: var(--color-text);
  cursor: pointer;
}

.dirty-tag {
  margin-left: 0.45rem;
  padding: 0.08rem 0.45rem;
  border-radius: var(--radius-xs);
  background: var(--color-warn-bg);
  color: var(--color-warn);
  font-size: var(--text-xs);
  font-weight: 500;
  vertical-align: middle;
}

.empty {
  padding: 2rem 1rem;
  text-align: center;
  font-size: var(--text-sm);
  color: var(--color-text-muted);
}

.record-list {
  display: flex;
  flex-direction: column;
  gap: 0.7rem;
}

.record-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 1rem;
  padding: 0.9rem 1.05rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-md);
  background: rgba(255, 255, 255, 0.025);
  transition: border-color 0.16s ease;
}

.record-item:hover {
  border-color: var(--color-border);
}

.record-item.is-failed {
  border-color: color-mix(in srgb, var(--color-danger, #ef4444) 40%, transparent);
}

.record-item__main {
  min-width: 0;
  flex: 1;
  overflow-wrap: anywhere;
}

.record-item__top {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.45rem;
  margin-bottom: 0.4rem;
}

.record-item__id {
  font-size: var(--text-sm);
  font-weight: 500;
  color: var(--color-text);
}

.record-item__meta {
  display: flex;
  flex-wrap: wrap;
  gap: 0.35rem 0.9rem;
  font-size: var(--text-xs);
  color: var(--color-text-muted);
  font-variant-numeric: tabular-nums;
}

.record-item__chain code {
  font-size: 0.72rem;
}

.record-item__dep {
  color: var(--color-accent);
}

.record-item__err {
  margin: 0.45rem 0 0;
  font-size: var(--text-xs);
  color: #f87171;
  word-break: break-word;
}

.record-item__ops {
  display: flex;
  flex: 0 0 auto;
  align-items: center;
  gap: 0.75rem;
}

.badge {
  display: inline-flex;
  align-items: center;
  padding: 0.12rem 0.5rem;
  border-radius: var(--radius-pill);
  font-size: 0.72rem;
  font-weight: 500;
}

.badge--full {
  background: color-mix(in srgb, var(--color-accent) 20%, transparent);
  color: var(--color-accent);
  border: 1px solid color-mix(in srgb, var(--color-accent) 38%, transparent);
}

.badge--inc {
  background: rgba(56, 189, 248, 0.16);
  color: #7dd3fc;
  border: 1px solid rgba(56, 189, 248, 0.34);
}

.badge--muted {
  background: rgba(255, 255, 255, 0.06);
  color: var(--color-text-muted);
  border: 1px solid var(--color-border-soft);
}

.badge--danger {
  background: rgba(239, 68, 68, 0.18);
  color: #fca5a5;
  border: 1px solid rgba(239, 68, 68, 0.4);
}

/* 原生 <dialog> 恢复确认弹窗 */
.restore-dialog {
  width: min(32rem, calc(100vw - 2rem));
  margin: auto;
  padding: 0;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  background: var(--color-glass-nav-strong, #161822);
  color: var(--color-text);
  box-shadow: var(--shadow-popover);
  overscroll-behavior: contain;
}

.restore-dialog::backdrop {
  background: rgba(6, 8, 14, 0.68);
  backdrop-filter: blur(6px);
}

.restore-dialog__body {
  padding: 1.4rem 1.5rem;
}

.restore-dialog__title {
  margin: 0 0 0.5rem;
  font-size: var(--text-lg);
  font-weight: 600;
}

.restore-dialog__desc {
  margin: 0 0 0.9rem;
  font-size: var(--text-sm);
  color: var(--color-text-muted);
  line-height: 1.6;
}

.restore-dialog__warn {
  margin-bottom: 1rem;
  padding: 0.75rem 0.9rem;
  border-radius: var(--radius-sm);
  border: 1px solid rgba(245, 158, 11, 0.38);
  background: rgba(245, 158, 11, 0.12);
  font-size: var(--text-xs);
  line-height: 1.6;
  color: var(--color-text);
}

.restore-dialog__checks {
  display: flex;
  flex-direction: column;
  gap: 0.65rem;
  margin-bottom: 1.25rem;
}

.restore-dialog__actions {
  display: flex;
  justify-content: flex-end;
  gap: 0.6rem;
}

.button--danger {
  border-color: rgba(239, 68, 68, 0.5);
  background: rgba(239, 68, 68, 0.22);
  color: #fecaca;
}

.button--danger:hover:not(:disabled) {
  background: rgba(239, 68, 68, 0.34);
}

@media (max-width: 56rem) {
  .stats-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}

@media (max-width: 40rem) {
  .form-grid {
    grid-template-columns: minmax(0, 1fr);
  }

  .record-item {
    flex-direction: column;
    align-items: flex-start;
  }

  .record-item__ops {
    width: 100%;
    justify-content: flex-end;
  }
  .head .head__actions { display: grid; width: 100%; grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .panel { padding: 1rem; }
}
</style>
