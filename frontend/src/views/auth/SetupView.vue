<script setup lang="ts">
/**
 * 首次初始化引导（规划书 6.1）。
 *
 * 四步：创建账号 → 注册第一枚 Passkey（可跳过第二枚）→ 绑定 TOTP → 保存恢复码。
 * 仅当 users 表为空时可进入，由路由守卫保证。
 */
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'

import { beginPasskeyRegistration, createAccount, finishPasskeyRegistration } from '../../api/auth'
import TotpBindPanel from '../../components/TotpBindPanel.vue'
import { createPasskey, describePasskeyError, isWebAuthnAvailable } from '../../composables/usePasskey'
import { setPageMeta } from '../../composables/usePageMeta'
import { useAuthStore } from '../../stores/auth'
import { areaPath } from '../../utils/nav'

type Step = 'account' | 'passkey' | 'totp' | 'recovery'

const router = useRouter()
const auth = useAuthStore()

const step = ref<Step>('account')
const username = ref('')
const displayName = ref('')
const deviceName = ref('')
const passkeyCount = ref(0)
const recoveryCodes = ref<string[]>([])
const savedConfirmed = ref(false)
const busy = ref(false)
const error = ref<string | null>(null)
const webAuthnAvailable = isWebAuthnAvailable()

const suggestedDeviceName = computed(() => {
  const ua = navigator.userAgent
  if (/Windows/i.test(ua)) return 'Windows 设备'
  if (/iPhone|iPad/i.test(ua)) return 'iPhone / iPad'
  if (/Macintosh/i.test(ua)) return 'Mac'
  if (/Android/i.test(ua)) return 'Android 设备'
  return '我的设备'
})

async function submitAccount(): Promise<void> {
  error.value = null
  busy.value = true
  try {
    await createAccount({
      username: username.value.trim(),
      display_name: displayName.value.trim(),
    })
    await auth.markInitialized()
    deviceName.value = suggestedDeviceName.value
    step.value = 'passkey'
  } catch (err) {
    error.value = err instanceof Error ? err.message : '创建账号失败'
  } finally {
    busy.value = false
  }
}

async function registerPasskey(): Promise<void> {
  error.value = null
  busy.value = true
  try {
    const { publicKey, state } = await beginPasskeyRegistration()
    const credential = await createPasskey(publicKey)
    await finishPasskeyRegistration({
      credential,
      state,
      device_name: deviceName.value.trim() || suggestedDeviceName.value,
    })
    passkeyCount.value += 1
  } catch (err) {
    error.value = describePasskeyError(err)
  } finally {
    busy.value = false
  }
}

async function goToTotpStep(): Promise<void> {
  error.value = null
  step.value = 'totp'
}

function onTotpBound(codes: string[]): void {
  recoveryCodes.value = codes
  step.value = 'recovery'
}

async function copyRecoveryCodes(): Promise<void> {
  try {
    await navigator.clipboard.writeText(recoveryCodes.value.join('\n'))
  } catch {
    error.value = '复制失败，请手动记录'
  }
}

async function finish(): Promise<void> {
  await auth.markInitialized()
  await router.push(areaPath('admin'))
}

onMounted(() => setPageMeta({ title: '初始化 · qingci-web' }))
</script>

<template>
  <div class="setup">
    <div class="setup__panel">
      <h1 class="setup__title">初始化站点</h1>
      <ol class="steps">
        <li :class="{ 'is-active': step === 'account' }">1 创建账号</li>
        <li :class="{ 'is-active': step === 'passkey' }">2 注册 Passkey</li>
        <li :class="{ 'is-active': step === 'totp' }">3 绑定 TOTP</li>
        <li :class="{ 'is-active': step === 'recovery' }">4 保存恢复码</li>
      </ol>

      <p v-if="error" class="alert">{{ error }}</p>

      <!-- 1 创建账号 -->
      <section v-if="step === 'account'" class="section">
        <p class="section__hint">
          单账号体系，仅能创建一次。用户名用于标识，显示名会出现在 Passkey 选择界面。
        </p>
        <label class="field">
          <span class="field__label">用户名</span>
          <input v-model="username" class="field__input" type="text" placeholder="qingci" />
        </label>
        <label class="field">
          <span class="field__label">显示名</span>
          <input v-model="displayName" class="field__input" type="text" placeholder="青瓷" />
        </label>
        <button
          class="button button--primary"
          type="button"
          :disabled="busy || username.trim().length < 3 || !displayName.trim()"
          @click="submitAccount"
        >
          {{ busy ? '创建中…' : '创建账号' }}
        </button>
      </section>

      <!-- 2 注册 Passkey -->
      <section v-else-if="step === 'passkey'" class="section">
        <p class="section__hint">
          注册第一枚 Passkey。建议之后再注册第二台设备，防止单设备丢失后无法登录。
        </p>
        <p v-if="!webAuthnAvailable" class="alert">
          当前浏览器不支持 WebAuthn，无法使用 Passkey。请改用支持 Passkey 的浏览器。
        </p>
        <label class="field">
          <span class="field__label">设备别名</span>
          <input v-model="deviceName" class="field__input" type="text" />
        </label>
        <p v-if="passkeyCount" class="ok">
          已注册 {{ passkeyCount }} 枚 Passkey
        </p>
        <div class="actions">
          <button
            class="button button--primary"
            type="button"
            :disabled="busy || !webAuthnAvailable"
            @click="registerPasskey"
          >
            {{ busy ? '等待设备确认…' : passkeyCount ? '再注册一枚' : '注册 Passkey' }}
          </button>
          <button
            class="button"
            type="button"
            :disabled="busy || passkeyCount === 0"
            @click="goToTotpStep"
          >
            下一步：绑定 TOTP
          </button>
        </div>
      </section>

      <!-- 3 绑定 TOTP -->
      <section v-else-if="step === 'totp'" class="section">
        <TotpBindPanel @bound="onTotpBound" />
      </section>

      <!-- 4 恢复码 -->
      <section v-else class="section">
        <p class="section__hint">
          以下 8 组恢复码**仅显示这一次**。当 Passkey 与验证器都不可用时，可用其中一组登录。
          请立即保存到密码管理器或离线位置。
        </p>
        <ul class="codes">
          <li v-for="code in recoveryCodes" :key="code">{{ code }}</li>
        </ul>
        <div class="actions">
          <button class="button" type="button" @click="copyRecoveryCodes">复制全部</button>
        </div>
        <label class="confirm">
          <input v-model="savedConfirmed" type="checkbox" />
          <span>我已妥善保存这些恢复码</span>
        </label>
        <button
          class="button button--primary"
          type="button"
          :disabled="!savedConfirmed"
          @click="finish"
        >
          进入后台
        </button>
      </section>
    </div>
  </div>
</template>

<style scoped>
.setup {
  display: flex;
  align-items: center;
  justify-content: center;
  min-height: 100vh;
  padding: 2rem 1.25rem;
}

.setup__panel {
  width: 100%;
  max-width: 32rem;
}

.setup__title {
  margin: 0 0 1.25rem;
  font-size: 1.5rem;
  font-weight: 600;
}

.steps {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem 1rem;
  margin: 0 0 1.5rem;
  padding: 0;
  list-style: none;
  font-size: 0.8125rem;
  color: rgba(154, 160, 166, 0.6);
}

.steps .is-active {
  color: var(--color-accent);
}

.section {
  display: flex;
  flex-direction: column;
  gap: 1rem;
}

.section__hint {
  margin: 0;
  font-size: 0.8125rem;
  line-height: 1.7;
  color: var(--color-text-muted);
}

.field {
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
}

.field__label {
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}

.field__input {
  width: 100%;
  padding: 0.5rem 0.7rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: rgba(255, 255, 255, 0.03);
  color: var(--color-text);
  font-size: 0.875rem;
}

.field__input:focus {
  outline: none;
  border-color: var(--color-accent);
}

.actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.75rem;
}

.button {
  padding: 0.5rem 1.1rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: transparent;
  font-size: 0.875rem;
  cursor: pointer;
}

.button:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

.button--primary {
  border-color: var(--color-accent);
  color: var(--color-accent);
}

.alert {
  margin: 0;
  padding: 0.6rem 0.8rem;
  border: 1px solid rgba(247, 118, 142, 0.5);
  border-radius: 0.375rem;
  font-size: 0.8125rem;
  color: #f7768e;
}

.ok {
  margin: 0;
  font-size: 0.8125rem;
  color: #9ece6a;
}

.codes {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 0.5rem;
  margin: 0;
  padding: 0.9rem;
  border: 1px solid var(--color-border);
  border-radius: 0.5rem;
  list-style: none;
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-size: 0.9375rem;
  letter-spacing: 0.06em;
}

.confirm {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  font-size: 0.875rem;
  color: var(--color-text-muted);
}
</style>
