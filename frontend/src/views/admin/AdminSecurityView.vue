<script setup lang="ts">
import PageHeader from '../../components/PageHeader.vue'
/**
 * 后台安全设置（规划书 6.2，流程见附录 A D50）。
 *
 * Passkey 设备管理、密码修改、TOTP 绑定状态与解绑、恢复码重新生成、登出。
 */
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import { onBeforeRouteLeave, useRouter } from 'vue-router'

import {
  beginPasskeyRegistration,
  changePassword,
  deletePasskey,
  disableTotp,
  fetchPasskeys,
  fetchSessions,
  finishPasskeyRegistration,
  regenerateRecoveryCodes,
  renamePasskey,
  revokeOtherSessions,
  revokeSession,
} from '../../api/auth'
import { createPasskey, describePasskeyError } from '../../composables/usePasskey'
import { useDialog } from '../../composables/useDialog'
import { useStepUp } from '../../composables/useStepUp'
import { useToast } from '../../composables/useToast'
import { setPageMeta } from '../../composables/usePageMeta'
import { useAuthStore } from '../../stores/auth'
import { areaPath } from '../../utils/nav'
import ContentPage from '../../components/ContentPage.vue'
import AdminNav from '../../components/AdminNav.vue'
import TotpBindPanel from '../../components/TotpBindPanel.vue'
import type { LoginSession, PasskeyCredential } from '../../api/types'
import { formatDateTime } from '../../utils/format'
import { describeDevice } from '../../utils/device'

const router = useRouter()

const dialog = useDialog()
const toast = useToast()
const stepUp = useStepUp()
const auth = useAuthStore()

const passkeys = ref<PasskeyCredential[]>([])
const sessions = ref<LoginSession[]>([])

/** 列表里有没有认不出的旧会话——有才显示那段解释，免得平时啰嗦。 */
const hasUnidentified = computed(() => sessions.value.some((item) => !item.user_agent))
const loading = ref(true)
const busy = ref(false)
const passkeyBusy = ref(false)
const loggingOut = ref(false)
const error = ref<string | null>(null)
const newDeviceName = ref('')
const showTotpBind = ref(false)
const freshRecoveryCodes = ref<string[]>([])
const currentPasswordInputRef = ref<HTMLInputElement | null>(null)
const newPasswordInputRef = ref<HTMLInputElement | null>(null)

const totpEnabled = computed(() => auth.user?.totp_enabled ?? false)
const recoveryRemaining = computed(() => auth.user?.recovery_codes_remaining ?? 0)

// ---------------- 密码 ----------------

/** 与后端 MIN_PASSWORD_LENGTH 一致；后端仍会再校验一次。 */
const MIN_PASSWORD_LENGTH = 10

const passwordSet = computed(() => auth.user?.password_set ?? false)
const showPasswordForm = ref(false)
const currentPassword = ref('')
const newPassword = ref('')
const confirmPassword = ref('')
const changeTotpCode = ref('')

const passwordMismatch = computed(
  () => confirmPassword.value.length > 0 && newPassword.value !== confirmPassword.value,
)

/**
 * 已设密码的账号必须证明身份；未设密码（历史账号）可直接设置。
 *
 * 这里刻意不在前端做强度校验——规则在后端一处维护，前端复制一份迟早会漂移。
 * 只拦「两次不一致」这种纯输入问题。
 */
const canSubmitPassword = computed(() => {
  if (newPassword.value.length < MIN_PASSWORD_LENGTH) return false
  if (newPassword.value !== confirmPassword.value) return false
  if (!passwordSet.value) return true
  // 旧密码或动态码至少给一个
  return currentPassword.value.length > 0 || changeTotpCode.value.trim().length >= 6
})

function resetPasswordForm(): void {
  showPasswordForm.value = false
  currentPassword.value = ''
  newPassword.value = ''
  confirmPassword.value = ''
  changeTotpCode.value = ''
}

async function submitPasswordChange(): Promise<void> {
  busy.value = true
  try {
    const result = await changePassword({
      new_password: newPassword.value,
      current_password: currentPassword.value || undefined,
      totp_code: changeTotpCode.value.trim() || undefined,
    })
    resetPasswordForm()
    await auth.refreshUser()
    await load(true)
    toast.success(
      result.sessions_revoked
        ? `密码已更新，同时下线了 ${result.sessions_revoked} 个其它会话`
        : '密码已更新',
    )
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '修改密码失败')
  } finally {
    busy.value = false
  }
}

async function load(silent = false): Promise<void> {
  if (!silent && !passkeys.value.length && !sessions.value.length) {
    loading.value = true
  }
  error.value = null
  try {
    // 两个都拉：Passkey 是「能用来登录的凭据」，会话是「已经登录的设备」，
    // 用户在安全页上需要同时看到这两件事。
    const [credentials, sessionList] = await Promise.all([
      fetchPasskeys(),
      fetchSessions(),
    ])
    passkeys.value = credentials
    sessions.value = sessionList.items
  } catch (err) {
    const msg = err instanceof Error ? err.message : '加载失败'
    if (silent || passkeys.value.length || sessions.value.length) {
      toast.error(msg)
    } else {
      error.value = msg
    }
  } finally {
    loading.value = false
  }
}

/**
 * 设备名。
 *
 * 加设备字段之前创建的会话没有 UA，认不出来 —— 与其笼统地写「未知设备」，不如说清
 * 原因：用户看到就知道「重新登录一次」即可，而不是以为功能坏了。
 */
function deviceLabel(session: LoginSession): string {
  if (session.user_agent) return describeDevice(session.user_agent)
  return '本功能上线前登录的设备'
}

/** 踢掉某台设备。当前设备不提供这个操作（后端也会拒），要用下方的「退出登录」。 */
async function revokeDevice(session: LoginSession): Promise<void> {
  const label = describeDevice(session.user_agent)
  const confirmed = await dialog.confirm({
    title: '撤销这台设备的登录',
    message: `将让「${label}」立即退出登录，需要重新验证身份才能回来。`,
    confirmText: '撤销',
    tone: 'danger',
  })
  if (!confirmed) return

  busy.value = true
  try {
    await revokeSession(session.id)
    sessions.value = sessions.value.filter((item) => item.id !== session.id)
    toast.success(`已撤销「${label}」的登录`)
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '撤销失败')
  } finally {
    busy.value = false
  }
}

async function addPasskey(): Promise<void> {
  // 补注册第二枚起必须复核身份：这一页必然已有 ≥1 枚（删最后一枚会被后端拒绝），
  // 所以这里无条件先问一次。初始化向导里的首枚不受影响（走 SetupView）。
  const stepUpCredential = await stepUp.request('添加新的 Passkey')
  if (!stepUpCredential) return
  passkeyBusy.value = true
  try {
    const { publicKey, state } = await beginPasskeyRegistration(stepUpCredential)
    const credential = await createPasskey(publicKey)
    await finishPasskeyRegistration({
      credential,
      state,
      device_name: newDeviceName.value.trim() || '新设备',
    })
    newDeviceName.value = ''
    toast.success('新 Passkey 已注册')
    await Promise.all([load(true), auth.refreshUser()])
  } catch (err) {
    toast.error(describePasskeyError(err))
  } finally {
    passkeyBusy.value = false
  }
}

async function rename(item: PasskeyCredential): Promise<void> {
  const name = await dialog.promptOne({
    title: '重命名设备',
    label: '设备别名',
    value: item.name,
    confirmText: '保存',
    validate: (v) => (v.trim() ? null : '名称不能为空'),
  })
  if (!name?.trim() || name === item.name) return
  busy.value = true
  try {
    await renamePasskey(item.credential_id, name.trim())
    await load(true)
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '重命名失败')
  } finally {
    busy.value = false
  }
}

async function remove(item: PasskeyCredential): Promise<void> {
  if (
      !(await dialog.confirm({
        title: `删除 Passkey「${item.name}」？`,
        message: '删除后该设备将无法用它登录。',
        tone: 'danger',
        confirmText: '删除',
      }))
    )
      return
  const credential = await stepUp.request(`删除 Passkey「${item.name}」`)
  if (!credential) return
  busy.value = true
  try {
    await deletePasskey(item.credential_id, credential)
    toast.success('已删除该 Passkey')
    await load(true)
  } catch (err) {
    // 后端会拒绝删除最后一枚，此处直接展示其提示
    toast.error(err instanceof Error ? err.message : '删除失败')
  } finally {
    busy.value = false
  }
}

async function turnOffTotp(): Promise<void> {
  if (
      !(await dialog.confirm({
        title: '解绑 TOTP？',
        message: '会同时作废全部恢复码，之后只能靠密码或 Passkey 登录。',
        tone: 'danger',
        confirmText: '解绑',
      }))
    )
      return
  const credential = await stepUp.request('关闭两步验证')
  if (!credential) return
  busy.value = true
  try {
    await disableTotp(credential)
    toast.success('TOTP 已解绑')
    await auth.refreshUser()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '解绑失败')
  } finally {
    busy.value = false
  }
}

async function regenerate(): Promise<void> {
  if (
      !(await dialog.confirm({
        title: '重新生成恢复码？',
        message: '现有的恢复码会立即作废。',
        tone: 'danger',
        confirmText: '重新生成',
      }))
    )
      return
  const credential = await stepUp.request('重新生成恢复码')
  if (!credential) return
  busy.value = true
  try {
    const data = await regenerateRecoveryCodes(credential)
    freshRecoveryCodes.value = data.recovery_codes
    await auth.refreshUser()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '生成失败')
  } finally {
    busy.value = false
  }
}

async function revokeAllOthers(): Promise<void> {
  const confirmed = await dialog.confirm({
    title: '下线其他全部设备？',
    message: '除当前设备外，所有已登录设备将立即失效，需要重新验证身份登录。',
    tone: 'danger',
    confirmText: '确认下线',
  })
  if (!confirmed) return
  busy.value = true
  try {
    const res = await revokeOtherSessions()
    await load(true)
    toast.success(res.revoked > 0 ? `已下线 ${res.revoked} 台其他设备` : '没有其他活跃设备')
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '操作失败')
  } finally {
    busy.value = false
  }
}

async function copyCodes(): Promise<void> {
  try {
    await navigator.clipboard.writeText(freshRecoveryCodes.value.join('\n'))
    toast.success('已复制到剪贴板')
  } catch {
    toast.error('复制失败，请手动记录')
  }
}

async function doLogout(): Promise<void> {
  if (loggingOut.value) return
  loggingOut.value = true
  try {
    await auth.logout()
    await router.replace(areaPath('admin', '/login'))
  } finally {
    loggingOut.value = false
  }
}

function openPasswordForm(): void {
  showPasswordForm.value = true
  void nextTick(() => {
    if (passwordSet.value) currentPasswordInputRef.value?.focus()
    else newPasswordInputRef.value?.focus()
  })
}

function beforeUnload(event: BeforeUnloadEvent): void {
  if (!freshRecoveryCodes.value.length) return
  event.preventDefault()
  event.returnValue = ''
}

onMounted(() => {
  setPageMeta({ title: '安全设置' })
  window.addEventListener('beforeunload', beforeUnload)
  void load()
})

onUnmounted(() => {
  window.removeEventListener('beforeunload', beforeUnload)
})

onBeforeRouteLeave(async () => {
  if (!freshRecoveryCodes.value.length) return true
  return dialog.confirm({
    title: '恢复码尚未妥善保存？',
    message: '新的恢复码仅显示这一次，离开此页面后将无法再次查看。',
    tone: 'warn',
    confirmText: '已保存，离开',
    cancelText: '留在此页',
  })
})
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <PageHeader title="安全设置" />

    <p v-if="error" class="alert">{{ error }}</p>

    <!-- Passkey -->
    <section class="block">
      <h2 class="block__title">Passkey 设备</h2>
      <p class="block__hint">
        至少保留一枚 Passkey。建议注册第二台设备，避免单设备丢失后无法登录。
      </p>

      <p v-if="loading" class="muted">加载中…</p>
      <ul v-else-if="passkeys.length" class="devices">
        <li v-for="item in passkeys" :key="item.credential_id" class="device">
          <div class="device__info">
            <span class="device__name">{{ item.name || '未命名设备' }}</span>
            <span class="device__meta">
              添加于 {{ formatDateTime(item.created_at) }}
              <template v-if="item.last_used_at">
                · 最近使用 {{ formatDateTime(item.last_used_at) }}
              </template>
              <template v-if="item.backup_eligible"> · 可同步</template>
            </span>
          </div>
          <div class="device__actions">
            <button class="link" type="button" :disabled="busy" @click="rename(item)">
              重命名
            </button>
            <button
              class="link link--danger"
              type="button"
              :disabled="busy || passkeys.length <= 1"
              @click="remove(item)"
            >
              删除
            </button>
          </div>
        </li>
      </ul>
      <p v-else class="muted">尚未注册任何 Passkey。</p>

      <div class="inline">
        <input
          v-model="newDeviceName"
          class="input"
          type="text"
          aria-label="新设备别名" placeholder="新设备别名，如 MacBook"
        />
        <button class="button button--sm" type="button" :disabled="busy || passkeyBusy" @click="addPasskey">
          {{ passkeyBusy ? '等待设备确认…' : '注册新设备' }}
        </button>
      </div>
    </section>

    <!-- 密码 -->
    <section class="block">
      <h2 class="block__title">密码</h2>
      <details class="login-policy">
        <summary>登录保护规则</summary>
        <p>同一 IP 多次验证失败会暂停密码登录，期间仍可使用 Passkey。账号连续失败 5 次后会另行延长等待时间。</p>
        <RouterLink :to="{name: 'admin-ops', query: {tab: 'protection'}}">管理限流规则和 IP 封禁 →</RouterLink>
      </details>
      <p class="block__hint">
        密码用于「密码 + 动态码」这条登录路径。Passkey 登录不受影响。
      </p>

      <p class="status">
        状态：<strong>{{ passwordSet ? '已设置' : '未设置' }}</strong>
        <template v-if="passwordSet && auth.user?.password_changed_at">
          · 最近修改 {{ formatDateTime(auth.user.password_changed_at) }}
        </template>
      </p>

      <p v-if="!passwordSet" class="block__hint">
        当前账号没有密码（可能是本次改动之前创建的）。设置一个即可启用密码登录。
      </p>

      <button
        v-if="!showPasswordForm"
        class="button button--sm"
        type="button"
        :disabled="busy"
        @click="openPasswordForm"
      >
        {{ passwordSet ? '修改密码' : '设置密码' }}
      </button>

      <form v-else class="password-form" @submit.prevent="canSubmitPassword && submitPasswordChange()">
        <label v-if="passwordSet" class="field">
          <span class="field__label">当前密码</span>
          <input
            ref="currentPasswordInputRef"
            v-model="currentPassword"
            class="field__input"
            type="password"
            autocomplete="current-password"
          />
        </label>
        <label v-if="passwordSet && totpEnabled" class="field">
          <span class="field__label">或输入验证器动态码</span>
          <input
            v-model="changeTotpCode"
            class="field__input"
            type="text"
            inputmode="numeric"
            placeholder="000000"
            maxlength="8"
          />
        </label>
        <label class="field">
          <span class="field__label">新密码（至少 {{ MIN_PASSWORD_LENGTH }} 位）</span>
          <input
            ref="newPasswordInputRef"
            v-model="newPassword"
            class="field__input"
            type="password"
            autocomplete="new-password"
          />
        </label>
        <label class="field">
          <span class="field__label">确认新密码</span>
          <input
            v-model="confirmPassword"
            class="field__input"
            type="password"
            autocomplete="new-password"
          />
        </label>
        <p v-if="passwordMismatch" class="hint hint--error">两次输入的新密码不一致</p>
        <p class="block__hint">
          修改成功后，其它设备上的登录会被强制下线，当前设备保持登录。
        </p>
        <div class="inline">
          <button
            class="button button--sm button--primary"
            type="submit"
            :disabled="busy || !canSubmitPassword"
          >
            {{ busy ? '提交中…' : '确认修改' }}
          </button>
          <button class="link" type="button" :disabled="busy" @click="resetPasswordForm">
            取消
          </button>
        </div>
      </form>
    </section>

    <!-- TOTP -->
    <section class="block">
      <h2 class="block__title">两步验证（TOTP）</h2>
      <p class="block__hint">
        绑定后，<strong>用密码登录</strong>时会额外要求一次验证器动态码
        （Passkey 登录不需要）。未绑定时密码即该路径的唯一凭据。
      </p>

      <p class="status">
        状态：<strong>{{ totpEnabled ? '已绑定' : '未绑定' }}</strong>
        <template v-if="totpEnabled">
          · 剩余恢复码 {{ recoveryRemaining }} 组
        </template>
      </p>

      <div v-if="totpEnabled" class="inline">
        <button class="button button--sm" type="button" :disabled="busy" @click="regenerate">
          重新生成恢复码
        </button>
        <button class="link link--danger" type="button" :disabled="busy" @click="turnOffTotp">
          解绑 TOTP
        </button>
      </div>

      <div v-else>
        <button
          v-if="!showTotpBind"
          class="button button--sm"
          type="button"
          @click="showTotpBind = true"
        >
          绑定 TOTP
        </button>
        <TotpBindPanel
          v-else
          cancellable
          @cancel="showTotpBind = false"
          @bound="
            (codes) => {
              freshRecoveryCodes = codes
              showTotpBind = false
              auth.refreshUser()
            }
          "
        />
      </div>

      <div v-if="freshRecoveryCodes.length" class="codes">
        <p class="block__hint">
          新的恢复码<strong>仅显示这一次</strong>，旧码已立即作废。请立即保存。
        </p>
        <ul class="codes__list">
          <li v-for="code in freshRecoveryCodes" :key="code">{{ code }}</li>
        </ul>
        <button class="button button--sm" type="button" @click="copyCodes">复制全部</button>
      </div>
    </section>

    <!-- 会话：已登录的设备 -->
    <section class="block">
      <div class="block__head-row">
        <h2 class="block__title">已登录设备</h2>
        <button
          v-if="sessions.length > 1"
          class="button button--sm"
          type="button"
          :disabled="busy"
          @click="revokeAllOthers"
        >
          下线其他全部设备
        </button>
      </div>
      <p class="block__hint">
        登录 IP 为登录时服务器看到的来源地址，使用代理或共享网络时可能是出口地址。
        <template v-if="hasUnidentified">旧设备重新登录后会更新记录。</template>
      </p>

      <p v-if="loading" class="muted">加载中…</p>
      <ul v-else-if="sessions.length" class="devices">
        <li v-for="item in sessions" :key="item.id" class="device">
          <div class="device__info">
            <span class="device__name" :title="item.user_agent || undefined">
              {{ deviceLabel(item) }}
              <span v-if="item.current" class="badge badge--on">当前设备</span>
            </span>
            <span class="device__meta">
              登录 IP <bdi>{{ item.ip_address || '未记录' }}</bdi>
              <template v-if="item.current && item.current_ip_address && item.current_ip_address !== item.ip_address">
                · 当前 IP <bdi>{{ item.current_ip_address }}</bdi>
              </template>
            </span>
            <span class="device__meta">
              登录于
              {{ formatDateTime(item.created_at) }}
              <template v-if="item.last_seen_at">
                · 最近活跃 {{ formatDateTime(item.last_seen_at) }}
              </template>
            </span>
          </div>
          <div class="device__actions">
            <!-- 当前设备不给撤销按钮：那应该走下面的「退出登录」 -->
            <button
              v-if="!item.current"
              class="link link--danger"
              type="button"
              :disabled="busy"
              @click="revokeDevice(item)"
            >
              撤销登录
            </button>
          </div>
        </li>
      </ul>
      <p v-else class="muted">没有其它已登录的设备。</p>

      <div class="inline">
        <button class="button button--sm" type="button" :disabled="loggingOut" @click="doLogout">
          {{ loggingOut ? '退出中…' : '退出登录' }}
        </button>
      </div>
    </section>
  </ContentPage>
</template>

<style scoped>
/* 安全页的四个分区（Passkey / 密码 / 两步验证 / 已登录设备）是**四件独立的事**：
   改密码不会影响 Passkey，解绑 TOTP 也不会影响设备列表。
   改版前它们只靠一条分隔线区分，滚到中间时分不清「当前在配哪一项」。
   现在各自成卡，边界与「这一块操作完就结束」的语义一致。 */
.block {
  margin-bottom: 1rem;
  padding: 1.15rem 1.3rem 1.25rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius);
  background: var(--color-surface);
  box-shadow: var(--shadow-card);
}

.block:last-child {
  margin-bottom: 0;
}

.block__title {
  margin: 0 0 0.6rem;
  font-size: var(--text-base);
  font-weight: 600;
}

.block__head-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.65rem;
  margin-bottom: 0.35rem;
}

.block__head-row .block__title {
  margin: 0;
}

.block__hint {
  margin: 0 0 0.9rem;
  font-size: 0.8125rem;
  line-height: 1.7;
  color: var(--color-text-muted);
}

.status {
  margin: 0 0 1rem;
  font-size: 0.875rem;
  color: var(--color-text-muted);
}

.muted {
  color: var(--color-text-muted);
  font-size: 0.875rem;
}

.devices {
  margin: 0 0 1rem;
  padding: 0;
  list-style: none;
}

.device {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  padding: 1rem 0;
  border-bottom: 1px solid var(--color-border-soft);
}

.login-policy {font-size:var(--text-sm);margin-block:.8rem 1.2rem;color:var(--color-text-muted);line-height:1.7}
.login-policy summary {cursor:pointer;color:var(--color-text-secondary)}
.device__info {
  min-width:0;overflow-wrap:anywhere;
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
}

.device__name {
  font-size: 0.9375rem;
}

.device__meta {
  line-height:1.6;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}

.device__actions {
  display: flex;
  gap: 0.8rem;
}

.inline {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.75rem;
}

/* 改密码表单：字段竖排，标签在上、输入框在下 */
.password-form {
  display: flex;
  flex-direction: column;
  gap: 0.9rem;
  max-width: 26rem;
}

.field {
  display: flex;
  flex-direction: column;
  gap: 0.35rem;
}

.field__label {
  font-size: 0.8125rem;
}

.input {
  flex: 1;
  min-width: 12rem;
  padding: 0.45rem 0.7rem;
  font-size: 0.875rem;
}

.codes {
  margin-top: 1.25rem;
}

.codes__list {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 0.5rem;
  margin: 0 0 0.9rem;
  padding: 0.9rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius);
  list-style: none;
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-size: 0.9375rem;
  letter-spacing: 0.06em;
}

.alert {
  margin: 0 0 1rem;
  padding: 0.6rem 0.8rem;
  font-size: 0.8125rem;
}

.ok {
  margin: 0 0 1rem;
  font-size: 0.8125rem;
  color: var(--color-ok);
}
</style>
