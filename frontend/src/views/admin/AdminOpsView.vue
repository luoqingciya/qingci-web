<script setup lang="ts">
import AdminTabBar from '../../components/AdminTabBar.vue'
import {
  Bell, TriangleAlert, Check, Save, ScrollText, Settings2, Activity, ShieldCheck, CloudUpload, Cpu, ListChecks, MonitorSmartphone,
  ShieldBan, HeartPulse, SlidersHorizontal, Mail, Webhook, History, ChartNoAxesCombined, CalendarClock,
} from '@lucide/vue'
import { useRoute, useRouter } from 'vue-router'
import LoginProtection from '../../components/ops/LoginProtection.vue'
import RequestProtection from '../../components/ops/RequestProtection.vue'
import RuntimeLogViewer from '../../components/ops/RuntimeLogViewer.vue'
import { downloadLog } from '../../utils/download'
import { moveTabFocus } from '../../utils/tabKeys'
import SelectField from '../../components/SelectField.vue'
import ConfigReview from '../../components/ConfigReview.vue'
/**
 * 后台运维中心页：
 * 1. 主动告警与定时任务（SMTP + 多平台 Webhook + 证书/备份/资源阈值 + 每日待办提醒）；
 * 2. 运行日志查看器（Rust 网关 / Nginx 错误与访问日志，支持搜索与级别筛选）；
 * 3. 安全与运维操作审计日志（登录、证书、备份恢复、SSH 票据等关键记录）。
 */
import { useFormGuard } from '../../composables/useFormGuard'
import { changedKeys } from '../../utils/configChanges'
import { computed, defineAsyncComponent, onMounted, onUnmounted, reactive, ref, watch } from 'vue'

import {
  banIpAddress,
  fetchAlertConfig,
  fetchAlertHistory,
  fetchAuditLogs,
  fetchRuntimeSettings,
  testAlertChannel,
  updateAlertConfig,
  updateRuntimeSettings,
  type OpsAlertConfig,
  type OpsAlertHistoryItem,
  type OpsAuditLog,
  type RuntimeSettingsView,
  type WebhookProvider,
} from '../../api/ops'
import {
  fetchTrafficSummary,
  resetTrafficSummary,
  type TrafficSummary,
} from '../../api/platform'
import ContentPage from '../../components/ContentPage.vue'
import PageHeader from '../../components/PageHeader.vue'
import PageState from '../../components/PageState.vue'
import Pagination from '../../components/Pagination.vue'
import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
import { useToast } from '../../composables/useToast'
import { formatDateTime } from '../../utils/format'

const toast = useToast()
const DeploymentJobs = defineAsyncComponent(() => import('../../components/ops/DeploymentJobs.vue'))
const dialog = useDialog()
const review = ref<InstanceType<typeof ConfigReview>>()

const route = useRoute()
const router = useRouter()
const PerformancePanel = defineAsyncComponent(() => import('../../components/ops/PerformancePanel.vue'))
const tabs = [
  ['alerts', '告警设置', '告警', Bell],
  ['performance', '性能监控', '性能', Activity],
  ['jobs', '版本与任务', '任务', CalendarClock],
  ['protection', '登录保护', '防护', ShieldCheck],
  ['requests', '访问防护', '反爬', ShieldBan],
  ['logs', '运行日志', '日志', ScrollText],
  ['audit', '操作审计', '审计', History],
  ['runtime', '动态参数', '参数', Settings2],
] as const
const activeTab = computed(() => tabs.find(([key]) => route.query.tab === key)?.[0] ?? 'alerts')
function selectTab(tab: string) {
  void router.replace({ query: { ...route.query, tab } })
}

// ---------------- 1. 告警与定时任务 ----------------
const alertLoading = ref(true)
const alertError = ref<string | null>(null)
const alertSaving = ref(false)
const testingChannel = ref<'all' | 'smtp' | 'webhook' | null>(null)
const rawConfig = ref<OpsAlertConfig | null>(null)

const savedAlerts = ref({})
const savedRuntime = ref({})
const alertForm = reactive({
  enabled: false,
  smtp_enabled: false,
  smtp_host: '',
  smtp_port: 465,
  smtp_user: '',
  smtp_password: '',
  smtp_from: '',
  notify_email: '',

  webhook_enabled: false,
  webhook_provider: 'generic' as WebhookProvider,
  webhook_url: '',
  webhook_secret: '',

  alert_ssl_failure: true,
  alert_ssl_expiring_days: 14,
  alert_backup_failure: true,
  alert_resource_enabled: true,
  disk_threshold_pct: 85,
  memory_threshold_pct: 90,
  todo_digest_enabled: false,
  todo_digest_hour: 8,
  cooldown_minutes: 60,
  quiet_hours_enabled: false,
  quiet_start_hour: 0,
  quiet_end_hour: 7,
  alert_login_new_device: true,
  alert_recovery_enabled: true,
  audit_retain_days: 90,
})

const activeRules = computed(() => [
  alertForm.alert_ssl_failure, alertForm.alert_backup_failure, alertForm.alert_resource_enabled,
  alertForm.todo_digest_enabled, alertForm.alert_login_new_device, alertForm.alert_recovery_enabled,
].filter(Boolean).length)
const activeChannels = computed(() =>
  [alertForm.smtp_enabled, alertForm.webhook_enabled].filter(Boolean).length,
)

// 测试接口使用服务端已保存的配置，不能把一次测试当作实时在线状态。
const lastTest = reactive<{ smtp?: boolean; webhook?: boolean }>({})
const alertSaved = ref(false)
let savedTimer: ReturnType<typeof setTimeout> | undefined
onUnmounted(() => clearTimeout(savedTimer))
const smtpSummary = computed(() => {
  if (alertForm.smtp_host) return alertForm.smtp_host + (alertForm.smtp_port ? ' · ' + alertForm.smtp_port : '')
  return rawConfig.value?.env_smtp_ready ? '使用环境变量' : '未配置 SMTP'
})
const webhookSummary = computed(() => {
  const provider = webhookProviders.find(p => p.code === alertForm.webhook_provider)?.label ?? 'Webhook'
  return provider + (alertForm.webhook_url.trim() ? ' · 待保存' : rawConfig.value?.has_webhook_url ? ' · 已配置' : ' · 未配置')
})
watch(alertForm, () => { alertSaved.value = false }, { flush:'sync' })

const alertHistory = ref<OpsAlertHistoryItem[]>([])
const alertHistoryTotal = ref(0)
const alertHistoryLoading = ref(false)
const traffic = ref<TrafficSummary | null>(null)

async function loadTraffic(): Promise<void> {
  try {
    traffic.value = await fetchTrafficSummary()
  } catch {
    // non-blocking
  }
}

async function handleResetTraffic(): Promise<void> {
  if (!await dialog.confirm({ title:'重置网关流量统计', message:'将清空累计数据与近 24 小时趋势，无法撤销。', tone:'danger', confirmText:'确认重置' })) return
  try {
    traffic.value = await resetTrafficSummary()
    toast.success('网关流量统计已重置')
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '重置失败')
  }
}

async function loadAlertHistory(): Promise<void> {
  alertHistoryLoading.value = true
  try {
    const res = await fetchAlertHistory(1, 15)
    alertHistory.value = res.items
    alertHistoryTotal.value = res.total
  } catch {
    // non-blocking
  } finally {
    alertHistoryLoading.value = false
  }
}

const webhookProviders: Array<{ code: WebhookProvider; label: string; hint: string }> = [
  { code: 'generic', label: '通用 JSON Webhook', hint: 'POST {"title","content","level","app","timestamp"}' },
  { code: 'wecom', label: '企业微信机器人', hint: '群机器人 Webhook 地址（Markdown 消息）' },
  { code: 'dingtalk', label: '钉钉机器人', hint: '群机器人 Webhook 地址，可选加签 Secret（SEC...）' },
  { code: 'bark', label: 'Bark 推送 (iOS)', hint: '如 https://api.day.app/<your-key>/' },
  { code: 'telegram', label: 'Telegram Bot', hint: 'URL 填 https://api.telegram.org/bot<TOKEN>/sendMessage，密钥栏填 chat_id' },
]

const currentProviderHint = computed(
  () => webhookProviders.find((p) => p.code === alertForm.webhook_provider)?.hint ?? '',
)

function hydrateAlertForm(cfg: OpsAlertConfig): void {
  rawConfig.value = cfg
  alertForm.enabled = cfg.enabled
  alertForm.smtp_enabled = cfg.smtp_enabled
  alertForm.smtp_host = cfg.smtp_host
  alertForm.smtp_port = cfg.smtp_port
  alertForm.smtp_user = cfg.smtp_user
  alertForm.smtp_password = ''
  alertForm.smtp_from = cfg.smtp_from
  alertForm.notify_email = cfg.notify_email

  alertForm.webhook_enabled = cfg.webhook_enabled
  alertForm.webhook_provider = (cfg.webhook_provider as WebhookProvider) || 'generic'
  alertForm.webhook_url = ''
  alertForm.webhook_secret = ''

  alertForm.alert_ssl_failure = cfg.alert_ssl_failure
  alertForm.alert_ssl_expiring_days = cfg.alert_ssl_expiring_days
  alertForm.alert_backup_failure = cfg.alert_backup_failure
  alertForm.alert_resource_enabled = cfg.alert_resource_enabled
  alertForm.disk_threshold_pct = cfg.disk_threshold_pct
  alertForm.memory_threshold_pct = cfg.memory_threshold_pct
  alertForm.todo_digest_enabled = cfg.todo_digest_enabled
  alertForm.todo_digest_hour = cfg.todo_digest_hour
  alertForm.cooldown_minutes = cfg.cooldown_minutes
  alertForm.quiet_hours_enabled = cfg.quiet_hours_enabled
  alertForm.quiet_start_hour = cfg.quiet_start_hour
  alertForm.quiet_end_hour = cfg.quiet_end_hour
  alertForm.alert_login_new_device = cfg.alert_login_new_device
  alertForm.alert_recovery_enabled = cfg.alert_recovery_enabled
  alertForm.audit_retain_days = cfg.audit_retain_days
  savedAlerts.value = { ...alertForm }
}

async function loadAlertConfig(): Promise<void> {
  alertLoading.value = true
  alertError.value = null
  try {
    const cfg = await fetchAlertConfig()
    hydrateAlertForm(cfg)
  } catch (err) {
    alertError.value = err instanceof Error ? err.message : '加载告警配置失败'
  } finally {
    alertLoading.value = false
  }
}

async function saveAlertConfig(): Promise<void> {
  if (alertSaving.value || !await review.value?.review(savedAlerts.value, alertForm)) return
  alertSaving.value = true
  try {
    const saved = await updateAlertConfig({
      enabled: alertForm.enabled,
      smtp_enabled: alertForm.smtp_enabled,
      smtp_host: alertForm.smtp_host.trim(),
      smtp_port: Number(alertForm.smtp_port) || 465,
      smtp_user: alertForm.smtp_user.trim(),
      smtp_password: alertForm.smtp_password.trim() ? alertForm.smtp_password.trim() : undefined,
      smtp_from: alertForm.smtp_from.trim(),
      notify_email: alertForm.notify_email.trim(),

      webhook_enabled: alertForm.webhook_enabled,
      webhook_provider: alertForm.webhook_provider,
      webhook_url: alertForm.webhook_url.trim() ? alertForm.webhook_url.trim() : undefined,
      webhook_secret: alertForm.webhook_secret.trim() ? alertForm.webhook_secret.trim() : undefined,

      alert_ssl_failure: alertForm.alert_ssl_failure,
      alert_ssl_expiring_days: Number(alertForm.alert_ssl_expiring_days) || 14,
      alert_backup_failure: alertForm.alert_backup_failure,
      alert_resource_enabled: alertForm.alert_resource_enabled,
      disk_threshold_pct: Number(alertForm.disk_threshold_pct) || 85,
      memory_threshold_pct: Number(alertForm.memory_threshold_pct) || 90,
      todo_digest_enabled: alertForm.todo_digest_enabled,
      todo_digest_hour: Number(alertForm.todo_digest_hour) || 8,
      cooldown_minutes: Number(alertForm.cooldown_minutes) || 60,
      quiet_hours_enabled: alertForm.quiet_hours_enabled,
      quiet_start_hour: Number(alertForm.quiet_start_hour) || 0,
      quiet_end_hour: Number(alertForm.quiet_end_hour) || 7,
      alert_login_new_device: alertForm.alert_login_new_device,
      alert_recovery_enabled: alertForm.alert_recovery_enabled,
      audit_retain_days: Number(alertForm.audit_retain_days) || 90,
    })
    hydrateAlertForm(saved)
    lastTest.smtp = lastTest.webhook = undefined
    clearTimeout(savedTimer)
    alertSaved.value = true
    savedTimer = setTimeout(() => { alertSaved.value = false }, 2100)
    toast.success('运维告警配置已保存')
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '保存告警配置失败')
  } finally {
    alertSaving.value = false
  }
}

async function handleTestAlert(channel: 'all' | 'smtp' | 'webhook'): Promise<void> {
  testingChannel.value = channel
  try {
    const res = await testAlertChannel(channel)
    if (channel !== 'webhook') lastTest.smtp = res.smtp?.ok
    if (channel !== 'smtp') lastTest.webhook = res.webhook?.ok
    if (res.sent && res.smtp?.ok !== false && res.webhook?.ok !== false) {
      toast.success('测试通知已发送，请检查邮箱或 Webhook 终端')
    } else {
      const reasons = [
        res.smtp && !res.smtp.ok ? `SMTP: ${res.smtp.error}` : '',
        res.webhook && !res.webhook.ok ? `Webhook: ${res.webhook.error}` : '',
        res.reason || '',
      ]
        .filter(Boolean)
        .join('；')
      toast.error(reasons || '未启用任何有效通知通道，请先保存配置')
    }
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '测试发送失败')
  } finally {
    testingChannel.value = null
  }
}

// ---------------- 3. 操作审计 ----------------
const auditItems = ref<OpsAuditLog[]>([])
const auditTotal = ref(0)
const auditPage = ref(1)
const auditPageSize = 25
const auditModule = ref('')
const auditLevel = ref('')
const auditKeyword = ref('')
const auditLoading = ref(false)

const auditPageCount = computed(() => Math.max(1, Math.ceil(auditTotal.value / auditPageSize)))

async function loadAudit(): Promise<void> {
  auditLoading.value = true
  try {
    const res = await fetchAuditLogs({
      module: auditModule.value || undefined,
      level: auditLevel.value || undefined,
      keyword: auditKeyword.value || undefined,
      page: auditPage.value,
      page_size: auditPageSize,
    })
    auditItems.value = res.items
    auditTotal.value = res.total
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '加载审计日志失败')
  } finally {
    auditLoading.value = false
  }
}

watch([auditModule, auditLevel], () => {
  auditPage.value = 1
  if (activeTab.value === 'audit') void loadAudit()
})

watch(auditPage, () => {
  if (activeTab.value === 'audit') void loadAudit()
})

async function handleBanIp(ip: string): Promise<void> {
  const cleaned = ip.trim()
  if (!cleaned) return
  const ok = await dialog.confirm({
    title: `封禁 IP：${cleaned}？`,
    message: '将把该 IP 加入 Nginx 黑名单并立即重载规则（All-in-One 模式下实时生效）。',
    tone: 'danger',
    confirmText: '确认封禁',
  })
  if (!ok) return
  try {
    const res = await banIpAddress(cleaned)
    toast.success(
      res.already_banned
        ? `${res.ip} 已在黑名单中`
        : `已封禁 ${res.ip}（共 ${res.total_banned} 条黑名单）`,
    )
    void loadAudit()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '封禁 IP 失败')
  }
}

// ---------------- 4. 动态运行参数（热生效） ----------------
const runtimeLoading = ref(false)
const runtimeSaving = ref(false)
const runtimeView = ref<RuntimeSettingsView | null>(null)
const runtimeForm = reactive({
  ai_enabled: 'env' as 'env' | 'true' | 'false',
  ai_base_url: '',
  ai_api_key: '',
  clear_ai_api_key: false,
  ai_model: '',
  ai_timeout: '' as string | number,
  upload_max_size_mb: '' as string | number,
  image_max_edge: '' as string | number,
  image_quality: '' as string | number,
  db_maintenance_interval_hours: '' as string | number,
  snapshot_retain_days: '' as string | number,
})

function hydrateRuntimeForm(view: RuntimeSettingsView): void {
  runtimeView.value = view
  runtimeForm.ai_enabled =
    view.ai_enabled === null ? 'env' : view.ai_enabled ? 'true' : 'false'
  runtimeForm.ai_base_url = view.ai_base_url || ''
  runtimeForm.ai_api_key = ''
  runtimeForm.clear_ai_api_key = false
  runtimeForm.ai_model = view.ai_model || ''
  runtimeForm.ai_timeout = view.ai_timeout ?? ''
  runtimeForm.upload_max_size_mb = view.upload_max_size_mb ?? ''
  runtimeForm.image_max_edge = view.image_max_edge ?? ''
  runtimeForm.image_quality = view.image_quality ?? ''
  runtimeForm.db_maintenance_interval_hours = view.db_maintenance_interval_hours ?? ''
  runtimeForm.snapshot_retain_days = view.snapshot_retain_days ?? ''
  savedRuntime.value = { ...runtimeForm }
}

async function loadRuntimeSettings(): Promise<void> {
  runtimeLoading.value = true
  try {
    hydrateRuntimeForm(await fetchRuntimeSettings())
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '加载动态参数失败')
  } finally {
    runtimeLoading.value = false
  }
}

function toOptNum(val: string | number): number | null {
  if (val === '' || val === null || val === undefined) return null
  const n = Number(val)
  return Number.isFinite(n) ? n : null
}

async function saveRuntimeSettings(): Promise<void> {
  if (runtimeSaving.value || !await review.value?.review(savedRuntime.value, runtimeForm)) return
  runtimeSaving.value = true
  try {
    const saved = await updateRuntimeSettings({
      ai_enabled: runtimeForm.ai_enabled === 'env' ? null : runtimeForm.ai_enabled === 'true',
      ai_base_url: runtimeForm.ai_base_url.trim() || null,
      ai_api_key: runtimeForm.ai_api_key.trim() || undefined,
      clear_ai_api_key: runtimeForm.clear_ai_api_key,
      ai_model: runtimeForm.ai_model.trim() || null,
      ai_timeout: toOptNum(runtimeForm.ai_timeout),
      upload_max_size_mb: toOptNum(runtimeForm.upload_max_size_mb),
      image_max_edge: toOptNum(runtimeForm.image_max_edge),
      image_quality: toOptNum(runtimeForm.image_quality),
      db_maintenance_interval_hours: toOptNum(runtimeForm.db_maintenance_interval_hours),
      snapshot_retain_days: toOptNum(runtimeForm.snapshot_retain_days),
    })
    hydrateRuntimeForm(saved)
    toast.success('动态运行参数已保存并热生效（无需重启容器）')
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '保存动态参数失败')
  } finally {
    runtimeSaving.value = false
  }
}

const unsaved = computed(() =>
  Boolean(rawConfig.value && changedKeys(savedAlerts.value, alertForm).length) ||
  Boolean(runtimeView.value && changedKeys(savedRuntime.value, runtimeForm).length))
useFormGuard(unsaved, computed(() => alertSaving.value || runtimeSaving.value))
watch(activeTab, (tab) => {
  if (tab === 'alerts' && !rawConfig.value && !alertError.value) {
    void loadAlertConfig()
    void loadAlertHistory()
  }
  if (tab === 'logs') void loadTraffic()
  if (tab === 'audit') void loadAudit()
  if (tab === 'runtime' && !runtimeView.value) void loadRuntimeSettings()
}, { immediate: true })

onMounted(() => {
  setPageMeta({ title: '运维中心' })
})

</script>

<template>
  <ContentPage area="admin">
    <ConfigReview ref="review" />

    <PageHeader class="ops-head" title="运维中心">
      <AdminTabBar class="ops-tabs form-tabs--compact" aria-label="运维功能" role="tablist" @keydown="moveTabFocus">
        <button v-for="[key, title, short, icon] in tabs" :key="key" type="button" role="tab"
          class="form-tab" :aria-label="title"
          :aria-selected="activeTab === key" :tabindex="activeTab === key ? 0 : -1"
          @click="selectTab(key)">
          <component :is="icon" :size="16" aria-hidden="true" />
          <span class="full-label">{{ title }}</span>
          <span class="short-label">{{ short }}</span>
        </button>
      </AdminTabBar>
    </PageHeader>
    <p v-if="unsaved" class="muted" role="status">{{ alertSaving || runtimeSaving ? '正在保存…' : '有尚未保存的运维设置' }}</p>

    <KeepAlive>
      <LoginProtection v-if="activeTab === 'protection'" />
      <RequestProtection v-else-if="activeTab === 'requests'" />
    </KeepAlive>
    <PerformancePanel v-if="activeTab === 'performance'" />
    <DeploymentJobs v-if="activeTab === 'jobs'" />

    <!-- ============ Tab 1: 告警与定时任务 ============ -->
    <section v-show="activeTab === 'alerts'">
      <PageState v-if="alertLoading && !rawConfig" kind="loading" title="正在加载运维告警配置" />
      <PageState
        v-else-if="alertError && !rawConfig"
        kind="error"
        title="加载失败"
        :description="alertError"
        action-label="重试"
        @action="loadAlertConfig"
      />

      <form v-else class="ops-stack" @submit.prevent="saveAlertConfig">
        <div class="card">
          <div class="card-head">
            <div>
              <h2 class="card-title inspection"><Activity :size="19" aria-hidden="true" />自动巡检</h2>
              <p class="muted card-sub">
                {{ activeRules }} 项规则已选 · {{ activeChannels }} 个通知通道已启用
              </p>
            </div>
            <label class="switch-label master-switch">
              <input v-model="alertForm.enabled" type="checkbox" class="admin-switch" role="switch" />
              <span>{{ alertForm.enabled ? '告警已启用' : '告警已暂停' }}</span>
            </label>
          </div>

          <div v-if="alertForm.enabled && !activeChannels" class="channel-notice" role="status">
            <TriangleAlert :size="17" aria-hidden="true" />
            <span>尚未启用通知通道。请在下方开启邮件或 Webhook 并保存，才能收到告警。</span>
          </div>
          <div class="rule-grid">
            <label class="check-card">
              <ShieldCheck :size="19" aria-hidden="true" />
              <input v-model="alertForm.alert_ssl_failure" type="checkbox" class="admin-switch" role="switch" />
              <span>
                <strong>证书续签与到期提醒</strong>
                <small class="muted">证书续签失败或临近到期时立即推送</small>
              </span>
            </label>
            <label class="check-card">
              <CloudUpload :size="19" aria-hidden="true" />
              <input v-model="alertForm.alert_backup_failure" type="checkbox" class="admin-switch" role="switch" />
              <span>
                <strong>备份失败告警</strong>
                <small class="muted">WebDAV 或 Git 定时备份异常时推送</small>
              </span>
            </label>
            <label class="check-card">
              <Cpu :size="19" aria-hidden="true" />
              <input v-model="alertForm.alert_resource_enabled" type="checkbox" class="admin-switch" role="switch" />
              <span>
                <strong>资源与服务异常</strong>
                <small class="muted">巡检磁盘、内存、数据库和已启用的搜索服务</small>
              </span>
            </label>
            <label class="check-card">
              <ListChecks :size="19" aria-hidden="true" />
              <input v-model="alertForm.todo_digest_enabled" type="checkbox" class="admin-switch" role="switch" />
              <span>
                <strong>每日待办到期摘要</strong>
                <small class="muted">按时推送今日和逾期待办</small>
              </span>
            </label>
            <label class="check-card">
              <MonitorSmartphone :size="19" aria-hidden="true" />
              <input v-model="alertForm.alert_login_new_device" type="checkbox" class="admin-switch" role="switch" />
              <span>
                <strong>新设备 / 新 IP 登录提醒</strong>
                <small class="muted">检测到未知来源 IP 或设备登录后台时推送</small>
              </span>
            </label>
            <label class="check-card">
              <HeartPulse :size="19" aria-hidden="true" />
              <input v-model="alertForm.alert_recovery_enabled" type="checkbox" class="admin-switch" role="switch" />
              <span>
                <strong>资源恢复通知</strong>
                <small class="muted">磁盘或内存回落至阈值 5% 以下时补发恢复消息</small>
              </span>
            </label>
          </div>

          <details class="ops-fold">
            <summary><SlidersHorizontal :size="17" aria-hidden="true" />阈值与通知时间<span>{{ alertForm.quiet_hours_enabled ? '免打扰已开启' : '全天接收' }}</span></summary>
            <label class="check-card">
              <input v-model="alertForm.quiet_hours_enabled" type="checkbox" class="admin-switch" role="switch" />
              <span>
                <strong>开启免打扰静默时段</strong>
                <small class="muted">仅暂停一般告警，紧急错误仍会发送</small>
              </span>
            </label>
          <div class="field-grid field-grid--5">
            <label class="field">
              <span>证书临期预警（天）</span>
              <input v-model.number="alertForm.alert_ssl_expiring_days" type="number" min="1" max="90" />
            </label>
            <label class="field">
              <span>磁盘告警阈值（%）</span>
              <input v-model.number="alertForm.disk_threshold_pct" type="number" min="50" max="99" />
            </label>
            <label class="field">
              <span>内存告警阈值（%）</span>
              <input v-model.number="alertForm.memory_threshold_pct" type="number" min="50" max="99" />
            </label>
            <label class="field">
              <span>待办摘要推送时段（0-23点）</span>
              <input v-model.number="alertForm.todo_digest_hour" type="number" min="0" max="23" />
            </label>
            <label class="field">
              <span>同项告警冷却（分钟）</span>
              <input v-model.number="alertForm.cooldown_minutes" type="number" min="5" max="1440" />
            </label>
            <label class="field">
              <span>静默开始（0-23点）</span>
              <input v-model.number="alertForm.quiet_start_hour" type="number" min="0" max="23" />
            </label>
            <label class="field">
              <span>静默结束（0-23点）</span>
              <input v-model.number="alertForm.quiet_end_hour" type="number" min="0" max="23" />
            </label>
            <label class="field">
              <span>审计与告警历史保留（天）</span>
              <input v-model.number="alertForm.audit_retain_days" type="number" min="7" max="3650" />
            </label>
          </div>
          </details>
        </div>

        <div class="channels">
          <!-- SMTP 通道 -->
          <details class="card ops-fold">
            <summary class="channel-summary">
              <Mail :size="18" aria-hidden="true" />
              <div>邮件通知<small>{{ smtpSummary }}</small></div>
              <span :class="{ enabled: alertForm.smtp_enabled }">{{ alertForm.smtp_enabled ? '已启用' : '未启用' }}
                <small v-if="lastTest.smtp != null" :class="lastTest.smtp ? 'test-ok' : 'test-failed'">
                  上次测试{{ lastTest.smtp ? '成功' : '失败' }}
                </small>
              </span>
            </summary>
            <div class="card-head">
              <div>
                <p class="muted card-sub">
                  留空时自动回退环境变量配置（当前环境变量：{{ rawConfig?.env_smtp_ready ? '已就绪' : '未配置' }}）。
                </p>
              </div>
              <label class="switch-label">
                <input v-model="alertForm.smtp_enabled" type="checkbox" class="admin-switch" role="switch" />
                <span>启用</span>
              </label>
            </div>

            <div class="field-grid">
              <label class="field">
                <span>SMTP 服务器</span>
                <input v-model="alertForm.smtp_host" type="text" placeholder="smtp.qq.com" />
              </label>
              <label class="field">
                <span>端口（465 SSL / 587 STARTTLS）</span>
                <input v-model.number="alertForm.smtp_port" type="number" min="1" max="65535" />
              </label>
              <label class="field">
                <span>SMTP 账号</span>
                <input v-model="alertForm.smtp_user" type="text" placeholder="user@example.com" />
              </label>
              <label class="field">
                <span>SMTP 授权码 {{ rawConfig?.has_smtp_password ? '（已保存，留空不改）' : '' }}</span>
                <input v-model="alertForm.smtp_password" type="password" autocomplete="new-password" placeholder="留空保持原授权码" />
              </label>
              <label class="field">
                <span>发件人地址（可选）</span>
                <input v-model="alertForm.smtp_from" type="text" placeholder="默认同 SMTP 账号" />
              </label>
              <label class="field">
                <span>接收告警邮箱</span>
                <input v-model="alertForm.notify_email" type="email" placeholder="admin@example.com" />
              </label>
            </div>

            <div class="card-actions">
              <small class="card-sub">使用已保存的配置测试</small>
              <button
                class="button button--sm"
                type="button"
                :disabled="testingChannel !== null || alertSaving"
                @click="handleTestAlert('smtp')"
              >
                {{ testingChannel === 'smtp' ? '发送中…' : '测试邮件通道' }}
              </button>
            </div>
          </details>

          <!-- Webhook 通道 -->
          <details class="card ops-fold">
            <summary class="channel-summary">
              <Webhook :size="18" aria-hidden="true" />
              <div>Webhook 推送<small>{{ webhookSummary }}</small></div>
              <span :class="{ enabled: alertForm.webhook_enabled }">{{ alertForm.webhook_enabled ? '已启用' : '未启用' }}
                <small v-if="lastTest.webhook != null" :class="lastTest.webhook ? 'test-ok' : 'test-failed'">
                  上次测试{{ lastTest.webhook ? '成功' : '失败' }}
                </small>
              </span>
            </summary>
            <div class="card-head">
              <div>
                <p class="muted card-sub">支持企业微信、钉钉、Bark、Telegram 及通用 JSON。</p>
              </div>
              <label class="switch-label">
                <input v-model="alertForm.webhook_enabled" type="checkbox" class="admin-switch" role="switch" />
                <span>启用</span>
              </label>
            </div>

            <div class="field-grid">
              <div class="field field--full">
                <span>平台类型</span>
                <SelectField v-model="alertForm.webhook_provider" aria-label="平台类型"
                :options="webhookProviders.map(p => ({ value:p.code, label:p.label }))" />
                <small class="muted">{{ currentProviderHint }}</small>
              </div>
              <label class="field field--full">
                <span>Webhook URL {{ rawConfig?.has_webhook_url ? '（已加密保存，留空不改）' : '' }}</span>
                <input
                  v-model="alertForm.webhook_url"
                  type="url"
                  autocomplete="off"
                  placeholder="https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key=..."
                />
              </label>
              <label class="field field--full">
                <span>
                  {{ alertForm.webhook_provider === 'telegram' ? 'Telegram Chat ID' : '签名密钥 / Secret（可选）' }}
                  {{ rawConfig?.has_webhook_secret ? '（已保存，留空不改）' : '' }}
                </span>
                <input
                  v-model="alertForm.webhook_secret"
                  type="password"
                  autocomplete="new-password"
                  placeholder="钉钉 SEC... 密钥或 Telegram chat_id"
                />
              </label>
            </div>

            <div class="card-actions">
              <small class="card-sub">使用已保存的配置测试</small>
              <button
                class="button button--sm"
                type="button"
                :disabled="testingChannel !== null || alertSaving"
                @click="handleTestAlert('webhook')"
              >
                {{ testingChannel === 'webhook' ? '推送中…' : '测试 Webhook' }}
              </button>
            </div>
          </details>
        </div>

        <div class="submit-bar">
          <span v-if="rawConfig?.updated_at" class="muted">
            上次保存：{{ formatDateTime(rawConfig.updated_at) }}
          </span>
          <div class="submit-bar__actions">
            <button
              class="button button--sm"
              type="button"
              :disabled="testingChannel !== null || alertSaving"
              @click="handleTestAlert('all')"
            >
              {{ testingChannel === 'all' ? '测试中…' : '测试全部已启通道' }}
            </button>
            <button class="button button--primary" type="submit" :class="{ 'is-saved': alertSaved }" :disabled="alertSaving || testingChannel !== null">
              <component :is="alertSaved ? Check : Save" :size="16" aria-hidden="true" />
              {{ alertSaving ? '保存中…' : alertSaved ? '保存成功' : '保存告警配置' }}
            </button>
          </div>
        </div>

        <details class="card ops-fold">
          <summary><History :size="17" aria-hidden="true" />投递记录<span>共 {{ alertHistoryTotal }} 条</span></summary>
          <div class="card-head">
            <div>
              <p class="muted card-sub">展示最近 {{ alertHistory.length }} 条告警投递、静默抑制与恢复通知（总计 {{ alertHistoryTotal }} 条）。</p>
            </div>
            <button class="button button--sm" type="button" :disabled="alertHistoryLoading" @click="loadAlertHistory">
              {{ alertHistoryLoading ? '刷新中…' : '刷新记录' }}
            </button>
          </div>
          <div v-if="!alertHistory.length" class="empty-tip">暂无告警发送记录</div>
          <div v-else class="table-wrap">
            <table class="data-table">
              <thead>
                <tr>
                  <th>时间</th>
                  <th>主题</th>
                  <th>状态</th>
                  <th>通道</th>
                  <th>说明</th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="h in alertHistory" :key="h.id">
                  <td class="mono nowrap">{{ h.created_at ? formatDateTime(h.created_at) : '—' }}</td>
                  <td>{{ h.subject }}</td>
                  <td>
                    <span
                      class="badge"
                      :class="h.status === 'failed' ? 'badge--error' : h.status === 'suppressed' ? 'badge--warning' : 'badge--info'"
                    >
                      {{ h.status }}
                    </span>
                  </td>
                  <td class="mono">{{ h.channels || '—' }}</td>
                  <td class="detail-cell">{{ h.detail }}</td>
                </tr>
              </tbody>
            </table>
          </div>
        </details>
      </form>
    </section>

    <!-- ============ Tab 2: 运行日志 ============ -->
    <section v-show="activeTab === 'logs'" class="ops-stack">
      <RuntimeLogViewer v-if="activeTab === 'logs'" />
      <details v-if="traffic" class="card ops-fold">
        <summary><ChartNoAxesCombined :size="17" aria-hidden="true" />网关流量统计 <span>{{ traffic.total_requests }} 次请求</span></summary>
        <div class="log-toolbar" style="margin-bottom: 0.75rem;">
          <strong>Rust 网关实时流量统计</strong>
          <div style="display: flex; gap: 0.5rem;">
            <button class="button button--sm" type="button" @click="loadTraffic">刷新</button>
            <button class="button button--sm" type="button" @click="handleResetTraffic">重置计数</button>
          </div>
        </div>
        <div style="display: grid; grid-template-columns: repeat(auto-fit, minmax(7rem, 1fr)); gap: 0.75rem; font-size: var(--text-xs);">
          <div><div class="muted">总请求</div><strong style="font-size: 1.2rem;">{{ traffic.total_requests }}</strong></div>
          <div><div class="muted">2xx</div><strong style="font-size: 1.2rem; color: var(--color-ok);">{{ traffic.status_2xx }}</strong></div>
          <div><div class="muted">3xx</div><strong style="font-size: 1.2rem;">{{ traffic.status_3xx }}</strong></div>
          <div><div class="muted">4xx</div><strong style="font-size: 1.2rem; color: var(--color-warn);">{{ traffic.status_4xx }}</strong></div>
          <div><div class="muted">5xx</div><strong style="font-size: 1.2rem; color: var(--color-danger);">{{ traffic.status_5xx }}</strong></div>
          <div><div class="muted">平均延迟</div><strong style="font-size: 1.2rem;">{{ traffic.avg_latency_ms }} ms</strong></div>
        </div>
        <div v-if="traffic.top_paths.length" style="margin-top: 0.75rem; font-size: 0.72rem; color: var(--color-text-muted);">
          热门路径：
          <code v-for="tp in traffic.top_paths.slice(0, 6)" :key="tp.path" style="margin-right: 0.65rem;">
            {{ tp.path }} ({{ tp.count }})
          </code>
        </div>
      </details>
    </section>

    <!-- ============ Tab 3: 操作审计 ============ -->
    <section v-show="activeTab === 'audit'" class="ops-stack">
      <div class="card">
        <div class="audit-toolbar">
          <SelectField v-model="auditModule" aria-label="模块筛选"
                :options="[{ value:'', label:'全部模块' }, { value:'auth', label:'认证登录' }, { value:'ssl', label:'证书与 DNS' }, { value:'backup', label:'备份与灾备' }, { value:'shell', label:'WebSSH 终端' }, { value:'ops', label:'运维配置' }]" />
          <SelectField v-model="auditLevel" aria-label="级别筛选"
                :options="[{ value:'', label:'全部级别' }, { value:'info', label:'info' }, { value:'warning', label:'warning' }, { value:'error', label:'error' }]" />
          <input
            v-model="auditKeyword"
            type="search"
            placeholder="搜索动作 / IP / 目标 / 详情…"
            @keyup.enter="() => { auditPage = 1; loadAudit() }"
          />
          <button
            class="button button--sm"
            type="button"
            :disabled="auditLoading"
            @click="loadAudit"
          >
            {{ auditLoading ? '查询中…' : '查询' }}
          </button>
          <button class="button button--sm" :disabled="auditLoading || !auditItems.length"
            @click="downloadLog('audit', auditItems.map(item => JSON.stringify(item)))">导出本页</button>
          <span class="muted audit-total">共 {{ auditTotal }} 条（保留 {{ alertForm.audit_retain_days }} 天）</span>
        </div>

        <div v-if="!auditItems.length && !auditLoading" class="empty-tip">暂无审计记录</div>
        <div v-else class="table-wrap">
          <table class="data-table">
            <thead>
              <tr>
                <th>时间</th>
                <th>模块 / 动作</th>
                <th>级别</th>
                <th>操作者 / IP</th>
                <th>目标</th>
                <th>详情</th>
                <th>操作</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="item in auditItems" :key="item.id">
                <td class="mono nowrap">{{ item.created_at ? formatDateTime(item.created_at) : '—' }}</td>
                <td class="mono nowrap">{{ item.module }} · {{ item.action }}</td>
                <td>
                  <span class="badge" :class="`badge--${item.level}`">{{ item.level }}</span>
                </td>
                <td class="mono nowrap">{{ item.actor || '—' }} <span class="muted">{{ item.ip_address }}</span></td>
                <td class="mono">{{ item.target || '—' }}</td>
                <td class="detail-cell">{{ item.detail || '—' }}</td>
                <td class="nowrap">
                  <button
                    v-if="item.ip_address && item.ip_address !== '127.0.0.1' && item.ip_address !== '::1'"
                    type="button"
                    class="link link--danger"
                    @click="handleBanIp(item.ip_address)"
                  >
                    封禁 IP
                  </button>
                  <span v-else class="muted">—</span>
                </td>
              </tr>
            </tbody>
          </table>
        </div>

        <Pagination
          v-if="auditPageCount > 1"
          :page="auditPage"
          :total-pages="auditPageCount"
          @change="(p) => (auditPage = p)"
        />
      </div>
    </section>

    <!-- ============ Tab 4: 动态运行参数（热生效） ============ -->
    <section v-show="activeTab === 'runtime'" class="ops-stack">
      <PageState v-if="runtimeLoading && !runtimeView" kind="loading" title="正在读取运行时参数" />
      <form v-else class="ops-stack" @submit.prevent="saveRuntimeSettings">
        <div class="card">
          <div class="card-head">
            <div>
              <h2 class="card-title">AI 助手</h2>
              <p class="muted card-sub">开启网关接管后，以下设置暂不生效。<RouterLink class="link" :to="{ name: 'admin-ai-gateway' }">管理 AI 网关</RouterLink></p>
              <p class="muted card-sub">
                留空自动回退环境变量（默认模型：{{ runtimeView?.defaults.ai_model || '未设置' }} · 状态：{{ runtimeView?.defaults.ai_enabled ? '启用' : '关闭' }}）。
              </p>
            </div>
          </div>
          <div class="field-grid">
            <div class="field">
              <span>AI 功能开关</span>
              <SelectField v-model="runtimeForm.ai_enabled" aria-label="启用 AI"
                :options="[{ value:'env', label:'跟随环境变量（' + (runtimeView?.defaults.ai_enabled ? '启用' : '关闭') + '）' }, { value:'true', label:'强制启用' }, { value:'false', label:'强制关闭' }]" />
            </div>
            <label class="field">
              <span>模型名称 (Model)</span>
              <input v-model="runtimeForm.ai_model" type="text" :placeholder="runtimeView?.defaults.ai_model || '如 gpt-4o-mini / deepseek-chat'" />
            </label>
            <label class="field">
              <span>OpenAI 兼容 Base URL</span>
              <input v-model="runtimeForm.ai_base_url" type="url" :placeholder="runtimeView?.defaults.ai_base_url || 'https://api.openai.com/v1'" />
            </label>
            <label class="field">
              <span>API Key {{ runtimeView?.has_ai_api_key ? '（已加密保存，留空不改）' : '' }}</span>
              <input v-model="runtimeForm.ai_api_key" type="password" autocomplete="new-password" placeholder="留空保持当前/环境变量密钥" />
            </label>
            <label class="field">
              <span>请求超时（秒）</span>
              <input v-model="runtimeForm.ai_timeout" type="number" min="5" max="180" step="1" :placeholder="String(runtimeView?.defaults.ai_timeout ?? 30)" />
            </label>
            <label class="inline-check" style="align-self: end; padding-bottom: 0.45rem;">
              <input v-model="runtimeForm.clear_ai_api_key" type="checkbox" />
              <span>清除已覆盖的 API Key（回落环境变量）</span>
            </label>
          </div>
        </div>

        <div class="two-col">
          <div class="card">
            <h2 class="card-title" style="margin-bottom: 0.75rem;">上传与图片压缩策略</h2>
            <div class="field-grid">
              <label class="field">
                <span>单文件上限（MB，默认 {{ runtimeView?.defaults.upload_max_size_mb ?? 12 }}）</span>
                <input v-model="runtimeForm.upload_max_size_mb" type="number" min="1" max="200" placeholder="留空用默认" />
              </label>
              <label class="field">
                <span>图片最大边长（px，默认 {{ runtimeView?.defaults.image_max_edge ?? 1920 }}）</span>
                <input v-model="runtimeForm.image_max_edge" type="number" min="320" max="4096" placeholder="留空用默认" />
              </label>
              <label class="field">
                <span>WebP 压缩质量（40-95，默认 {{ runtimeView?.defaults.image_quality ?? 80 }}）</span>
                <input v-model="runtimeForm.image_quality" type="number" min="40" max="95" placeholder="留空用默认" />
              </label>
            </div>
          </div>

          <div class="card">
            <h2 class="card-title" style="margin-bottom: 0.75rem;">数据库自动规整与抓拍清理</h2>
            <div class="field-grid">
              <label class="field">
                <span>自动规整周期（小时，0 关闭，默认 {{ runtimeView?.defaults.db_maintenance_interval_hours ?? 6 }}）</span>
                <input v-model="runtimeForm.db_maintenance_interval_hours" type="number" min="0" max="168" placeholder="留空用默认" />
              </label>
              <label class="field">
                <span>考试抓拍保留天数（默认 {{ runtimeView?.defaults.snapshot_retain_days ?? 30 }}）</span>
                <input v-model="runtimeForm.snapshot_retain_days" type="number" min="1" max="365" placeholder="留空用默认" />
              </label>
            </div>
          </div>
        </div>

        <div class="submit-bar">
          <span class="muted">保存后立即生效。</span>
          <button class="button button--primary" type="submit" :disabled="runtimeSaving">
            {{ runtimeSaving ? '保存中…' : '保存并热生效' }}
          </button>
        </div>
      </form>
    </section>
  </ContentPage>
</template>

<style scoped>
.ops-head .ops-tabs { margin:0; }
@media(max-width:44rem) {
  .ops-head :deep(.title) { font-size:1.3rem; }
  .ops-tabs { width:100%; }
}
.ops-stack {
  display: flex;
  flex-direction: column;
  gap: 1.4rem;
}
.card {
  min-width:0; overflow-wrap:anywhere;
  padding: 1.15rem 1.25rem;
  border-radius: var(--radius-md);
  border: 1px solid var(--color-border-soft);
  background: var(--color-surface);
}
.card-head {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  justify-content: space-between;
  gap: 0.75rem;
  margin-bottom: 1rem;
}
.card-title {
  margin: 0;
  font-size: var(--text-base);
}
.inspection { display:flex; align-items:center; gap:.55rem; }
.inspection svg, .ops-fold summary svg { color:var(--color-accent); flex:none; }
.card-sub {
  color:var(--color-text-muted);
  margin: 0.25rem 0 0;
  font-size: var(--text-xs);
}
.switch-label {
  min-height:44px;
  display: inline-flex;
  align-items: center;
  gap: 0.45rem;
  font-size: var(--text-sm);
  font-weight: 500;
  cursor: pointer;
}
.rule-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 23rem), 1fr));
  gap: 0 2.5rem;
  margin-bottom: .25rem;
}
.check-card {
  display: flex;
  align-items: center;
  gap: .85rem;
  padding:1rem 0;
  border-top:1px solid var(--color-border-soft);
  cursor: pointer;
}
.check-card svg { color:var(--color-text-muted); flex:none; }
.check-card:has(:checked) svg { color:var(--color-text-secondary); }
.master-switch { padding-inline:.85rem; border-radius:var(--radius-sm); background:var(--color-hover); }
.master-switch:has(:checked) { color:var(--color-accent); background:var(--color-accent-soft); }
.channel-notice { display:flex; align-items:center; gap:.7rem; background:var(--color-warn-bg); color:var(--color-warn); padding:.75rem 1rem; border-radius:var(--radius-sm); font-size:var(--text-sm); margin-bottom:.85rem; }
.channel-notice svg { flex:none; }
.ops-fold .channel-summary { padding-block:.4rem; }
.channel-summary > div { flex:1; min-width:0; }
.channel-summary small { display:block; margin-top:.22rem; font-size:var(--text-xs); font-weight:400; color:var(--color-text-muted); }
.channel-summary > span { text-align:right; }
.channel-summary .test-ok { color:var(--color-ok); }
.channel-summary .test-failed { color:var(--color-danger); }
@media(max-width:32rem) {
  .master-switch { width:100%; justify-content:space-between; flex-direction:row-reverse; }
  .rule-grid .check-card { gap:.65rem; }
  .rule-grid .check-card svg { display:none; }
  .ops-fold .channel-summary { gap:.45rem; }
}
.check-card .admin-switch { order:1; margin-left:auto; }
.check-card:hover strong { color:var(--color-accent); }
.check-card strong {
  display: block;
  font-size: var(--text-sm);
}
.check-card small {
  color:var(--color-text-muted);
  display: block;
  font-size: var(--text-xs);
  margin-top: 0.3rem;
}
.two-col {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 21rem), 1fr));
  gap: 1rem;
}
.field-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 1rem;
}
.field-grid--5 {
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 13rem), 1fr));
}
.field {
  display: flex;
  flex-direction: column;
  gap: 0.3rem;
  font-size: var(--text-xs);
}
.field--full {
  grid-column: 1 / -1;
}
.field input,
.audit-toolbar input {
  min-width:0; min-height:2.55rem;
  padding: 0.6rem 0.75rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-xs);
  background: var(--color-input);
  color: var(--color-text);
  font-size: var(--text-xs);
}
.card-actions {
  margin-top: 0.85rem;
  display: flex;
  justify-content: flex-end;
}
.submit-bar {
  position: sticky; bottom: 0; z-index: 4; padding-bottom:env(safe-area-inset-bottom);
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  padding:.75rem 0 calc(.75rem + env(safe-area-inset-bottom));
  border-top:1px solid var(--color-border);
  background:var(--color-canvas-admin);
  font-size: var(--text-xs);
}
.submit-bar__actions {
  display: flex;
  gap: 0.55rem;
}
.log-toolbar {
  display: flex;
  flex-direction: column;
  gap: 0.7rem;
  margin-bottom: 0.7rem;
}
.audit-toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.5rem;
}
.audit-toolbar input[type='search'] {
  min-width: min(100%, 13rem);
  flex: 1;
}
.size-tag {
  margin-left: 0.35rem;
  opacity: 0.72;
  font-size: 0.7em;
}
.inline-check {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  font-size: var(--text-xs);
}
.empty-tip {
  padding: 2rem 1rem;
  text-align: center;
  color: var(--color-text-dim);
  font-size: var(--text-sm);
}
.audit-total {
  font-size: var(--text-xs);
  margin-left: auto;
}
.table-wrap {
  overflow-x: auto;
  margin-top: 0.75rem;
}
.data-table {
  width: 100%;
  border-collapse: collapse;
  font-size: var(--text-xs);
}
.data-table th,
.data-table td {
  text-align: left;
  padding: 0.55rem 0.65rem;
  border-bottom: 1px solid var(--color-border-soft);
}
.data-table th {
  color: var(--color-text-dim);
  font-weight: 500;
}
.nowrap {
  white-space: nowrap;
}
.detail-cell {
  max-width: 26rem;
  word-break: break-word;
}
.badge {
  display: inline-block;
  padding: 0.1rem 0.45rem;
  border-radius: 999px;
  font-size: 0.7rem;
  font-weight: 500;
}
.badge--info {
  background: rgba(126, 183, 232, 0.16);
  color: #7eb7e8;
}
.badge--warning {
  background: rgba(232, 205, 149, 0.18);
  color: #e8cd95;
}
.badge--error {
  background: rgba(221, 127, 134, 0.2);
  color: #dd7f86;
}
.channels { display:grid; gap:.85rem; }
.ops-fold summary {
  display:flex; align-items:center; gap:.75rem; list-style:none;
  font-weight:600; cursor:pointer; min-height:2.5rem; font-size:var(--text-sm);
}
.ops-fold summary::-webkit-details-marker {display:none}
.ops-fold summary span {margin-left:auto; font-size:var(--text-xs); font-weight:400; color:var(--color-text-muted)}
.ops-fold summary::after {content:''; width:.48rem; height:.48rem; border-right:1.5px solid currentColor; border-bottom:1.5px solid currentColor; transform:rotate(45deg); margin:0 .2rem .3rem}
.ops-fold[open]>summary::after {transform:rotate(225deg); margin-block:.3rem 0}
.ops-fold summary:hover, .ops-fold summary .enabled {color:var(--color-accent)}
.ops-fold:not(.card) {border-top:1px solid var(--color-border-soft); padding-top:.65rem}
.ops-fold[open]>summary {margin-bottom:1rem}
.ops-fold.card {padding-block:.65rem}
.ops-fold.card[open] {padding-bottom:1.25rem}
.ops-fold .check-card {margin-bottom:.5rem}
.submit-bar__actions {flex-wrap:wrap}
.field {min-width:0; gap:.45rem; font-size:var(--text-sm)}
@media (max-width: 48rem) {
  .submit-bar {position:static}
  .card {padding:1rem}
  .submit-bar__actions {width:100%}
  .submit-bar__actions button {flex:auto}

  .field-grid {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>
