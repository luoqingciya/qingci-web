<script setup lang="ts">
/**
 * 后台安全设置（规划书 6.2）。
 *
 * Passkey 设备管理、TOTP 绑定状态与解绑、恢复码重新生成、登出。
 */
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'

import {
  beginPasskeyRegistration,
  deletePasskey,
  disableTotp,
  fetchPasskeys,
  finishPasskeyRegistration,
  regenerateRecoveryCodes,
  renamePasskey,
} from '../../api/auth'
import { createPasskey, describePasskeyError } from '../../composables/usePasskey'
import { setPageMeta } from '../../composables/usePageMeta'
import { useAuthStore } from '../../stores/auth'
import { areaPath } from '../../utils/nav'
import ContentPage from '../../components/ContentPage.vue'
import AdminNav from '../../components/AdminNav.vue'
import TotpBindPanel from '../../components/TotpBindPanel.vue'
import type { PasskeyCredential } from '../../api/types'
import { formatDateTime } from '../../utils/format'

const router = useRouter()
const auth = useAuthStore()

const passkeys = ref<PasskeyCredential[]>([])
const loading = ref(true)
const busy = ref(false)
const error = ref<string | null>(null)
const notice = ref<string | null>(null)
const newDeviceName = ref('')
const showTotpBind = ref(false)
const freshRecoveryCodes = ref<string[]>([])

const totpEnabled = computed(() => auth.user?.totp_enabled ?? false)
const recoveryRemaining = computed(() => auth.user?.recovery_codes_remaining ?? 0)

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    passkeys.value = await fetchPasskeys()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '加载失败'
  } finally {
    loading.value = false
  }
}

async function addPasskey(): Promise<void> {
  busy.value = true
  error.value = null
  notice.value = null
  try {
    const { publicKey, state } = await beginPasskeyRegistration()
    const credential = await createPasskey(publicKey)
    await finishPasskeyRegistration({
      credential,
      state,
      device_name: newDeviceName.value.trim() || '新设备',
    })
    newDeviceName.value = ''
    notice.value = '新 Passkey 已注册'
    await Promise.all([load(), auth.refreshUser()])
  } catch (err) {
    error.value = describePasskeyError(err)
  } finally {
    busy.value = false
  }
}

async function rename(item: PasskeyCredential): Promise<void> {
  const name = window.prompt('设备别名', item.name)
  if (!name?.trim() || name === item.name) return
  busy.value = true
  try {
    await renamePasskey(item.credential_id, name.trim())
    await load()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '重命名失败'
  } finally {
    busy.value = false
  }
}

async function remove(item: PasskeyCredential): Promise<void> {
  if (!window.confirm(`删除 Passkey「${item.name}」？删除后该设备将无法登录。`)) return
  busy.value = true
  error.value = null
  try {
    await deletePasskey(item.credential_id)
    notice.value = '已删除该 Passkey'
    await load()
  } catch (err) {
    // 后端会拒绝删除最后一枚，此处直接展示其提示
    error.value = err instanceof Error ? err.message : '删除失败'
  } finally {
    busy.value = false
  }
}

async function turnOffTotp(): Promise<void> {
  if (!window.confirm('解绑 TOTP 会同时作废全部恢复码，确定继续？')) return
  busy.value = true
  try {
    await disableTotp()
    notice.value = 'TOTP 已解绑'
    await auth.refreshUser()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '解绑失败'
  } finally {
    busy.value = false
  }
}

async function regenerate(): Promise<void> {
  if (!window.confirm('重新生成会立即作废现有恢复码，确定继续？')) return
  busy.value = true
  try {
    const data = await regenerateRecoveryCodes()
    freshRecoveryCodes.value = data.recovery_codes
    await auth.refreshUser()
  } catch (err) {
    error.value = err instanceof Error ? err.message : '生成失败'
  } finally {
    busy.value = false
  }
}

async function copyCodes(): Promise<void> {
  try {
    await navigator.clipboard.writeText(freshRecoveryCodes.value.join('\n'))
    notice.value = '已复制到剪贴板'
  } catch {
    error.value = '复制失败，请手动记录'
  }
}

async function doLogout(): Promise<void> {
  await auth.logout()
  await router.replace(areaPath('admin', '/login'))
}

onMounted(() => {
  setPageMeta({ title: '安全设置' })
  void load()
})
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <h1 class="title">安全设置</h1>

    <p v-if="error" class="alert">{{ error }}</p>
    <p v-else-if="notice" class="ok">{{ notice }}</p>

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
          placeholder="新设备别名，如 MacBook"
        />
        <button class="button" type="button" :disabled="busy" @click="addPasskey">
          {{ busy ? '等待设备确认…' : '注册新设备' }}
        </button>
      </div>
    </section>

    <!-- TOTP -->
    <section class="block">
      <h2 class="block__title">两步验证（TOTP）</h2>
      <p class="block__hint">
        已绑定 TOTP 时，Passkey 通过后还需输入验证器动态码。
      </p>

      <p class="status">
        状态：<strong>{{ totpEnabled ? '已绑定' : '未绑定' }}</strong>
        <template v-if="totpEnabled">
          · 剩余恢复码 {{ recoveryRemaining }} 组
        </template>
      </p>

      <div v-if="totpEnabled" class="inline">
        <button class="button" type="button" :disabled="busy" @click="regenerate">
          重新生成恢复码
        </button>
        <button class="link link--danger" type="button" :disabled="busy" @click="turnOffTotp">
          解绑 TOTP
        </button>
      </div>

      <div v-else>
        <button
          v-if="!showTotpBind"
          class="button"
          type="button"
          @click="showTotpBind = true"
        >
          绑定 TOTP
        </button>
        <TotpBindPanel
          v-else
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
          新的恢复码**仅显示这一次**，旧码已立即作废。请立即保存。
        </p>
        <ul class="codes__list">
          <li v-for="code in freshRecoveryCodes" :key="code">{{ code }}</li>
        </ul>
        <button class="button" type="button" @click="copyCodes">复制全部</button>
      </div>
    </section>

    <!-- 会话 -->
    <section class="block">
      <h2 class="block__title">会话</h2>
      <button class="button" type="button" @click="doLogout">退出登录</button>
    </section>
  </ContentPage>
</template>

<style scoped>
.title {
  margin: 0 0 1.5rem;
  font-size: 1.5rem;
  font-weight: 600;
}

.block {
  margin-bottom: 2.5rem;
  padding-bottom: 2rem;
  border-bottom: 1px solid rgba(255, 255, 255, 0.06);
}

.block:last-child {
  border-bottom: none;
}

.block__title {
  margin: 0 0 0.6rem;
  font-size: 1.0625rem;
  font-weight: 600;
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
  padding: 0.7rem 0;
  border-bottom: 1px solid rgba(255, 255, 255, 0.05);
}

.device__info {
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
}

.device__name {
  font-size: 0.9375rem;
}

.device__meta {
  font-size: 0.75rem;
  color: rgba(154, 160, 166, 0.8);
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

.input {
  flex: 1;
  min-width: 12rem;
  padding: 0.45rem 0.7rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: rgba(255, 255, 255, 0.03);
  color: var(--color-text);
  font-size: 0.875rem;
}

.input:focus {
  outline: none;
  border-color: var(--color-accent);
}

.button {
  padding: 0.45rem 1rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: transparent;
  font-size: 0.8125rem;
  cursor: pointer;
}

.button:disabled {
  opacity: 0.45;
  cursor: not-allowed;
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
  border-radius: 0.5rem;
  list-style: none;
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-size: 0.9375rem;
  letter-spacing: 0.06em;
}

.alert {
  margin: 0 0 1rem;
  padding: 0.6rem 0.8rem;
  border: 1px solid rgba(247, 118, 142, 0.5);
  border-radius: 0.375rem;
  font-size: 0.8125rem;
  color: #f7768e;
}

.ok {
  margin: 0 0 1rem;
  font-size: 0.8125rem;
  color: #9ece6a;
}
</style>
