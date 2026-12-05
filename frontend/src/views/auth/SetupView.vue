<script setup lang="ts">
/**
 * 首次初始化引导（规划书 6.1，流程见附录 A D50）。
 *
 * 四步：创建账号与密码 → 注册第一枚 Passkey（**必需，不可跳过**）→
 * 绑定 TOTP（**可跳过**）→ 保存恢复码（绑了 TOTP 才有）。
 * 仅当 users 表为空时可进入，由路由守卫保证。
 *
 * 「Passkey 必需」是有意的：它是免二次因子的那条登录路径，也是丢密码时的
 * 唯一可靠退路。允许跳过等于把账号的强度交给一个可选步骤。
 */
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'

import {
  beginPasskeyRegistration,
  createAccount,
  fetchSetupStatus,
  finishPasskeyRegistration,
} from '../../api/auth'
import TotpBindPanel from '../../components/TotpBindPanel.vue'
import { createPasskey, describePasskeyError, isWebAuthnAvailable } from '../../composables/usePasskey'
import { setPageMeta } from '../../composables/usePageMeta'
import { useStepUp } from '../../composables/useStepUp'
import { useAuthStore } from '../../stores/auth'
import { areaPath } from '../../utils/nav'

type Step = 'account' | 'passkey' | 'totp' | 'recovery'

/** 与后端 MIN_PASSWORD_LENGTH 保持一致；后端仍会再校验一次。 */
const MIN_PASSWORD_LENGTH = 10

const router = useRouter()
const auth = useAuthStore()
const stepUp = useStepUp()

const step = ref<Step>('account')
const username = ref('')
const displayName = ref('')
const password = ref('')
const passwordConfirm = ref('')
// 服务端配了 SETUP_TOKEN 才显示；见 fetchSetupStatus 的 requires_token
const setupToken = ref('')
const requiresToken = ref(false)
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

/** 密码两端不一致时提前拦住，省掉一次往返（也避免误建出记不住的密码）。 */
const passwordMismatch = computed(
  () => passwordConfirm.value.length > 0 && password.value !== passwordConfirm.value,
)

const canCreateAccount = computed(
  () =>
    username.value.trim().length >= 3 &&
    displayName.value.trim().length > 0 &&
    password.value.length >= MIN_PASSWORD_LENGTH &&
    password.value === passwordConfirm.value &&
    (!requiresToken.value || setupToken.value.trim().length > 0),
)

async function submitAccount(): Promise<void> {
  error.value = null
  busy.value = true
  try {
    await createAccount({
      username: username.value.trim(),
      display_name: displayName.value.trim(),
      password: password.value,
      setup_token: requiresToken.value ? setupToken.value.trim() : undefined,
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
  let stepUpCred: { password?: string; totp_code?: string } | undefined
  if (passkeyCount.value > 0) {
    if (password.value) {
      stepUpCred = { password: password.value }
    } else {
      const requested = await stepUp.request('添加 Passkey')
      if (!requested) return
      stepUpCred = requested
    }
  }
  busy.value = true
  try {
    const { publicKey, state } = await beginPasskeyRegistration(stepUpCred)
    const credential = await createPasskey(publicKey)
    await finishPasskeyRegistration({
      credential,
      state,
      device_name: deviceName.value.trim() || suggestedDeviceName.value,
    })
    passkeyCount.value += 1
    // 告诉路由守卫「向导已过第二步」，否则再进 /setup 会被当成已完成
    auth.markPasskeyRegistered()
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

/** 跳过 TOTP：不绑也能用，只是密码路径少一层保护。 */
async function skipTotp(): Promise<void> {
  await finish()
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

onMounted(async () => {
  setPageMeta({ title: '初始化 · 清辞' })
  // 部署时设了引导口令的话，这里要知道——否则用户会撞一个 403 却看不到输入框
  try {
    const status = await fetchSetupStatus()
    requiresToken.value = status.requires_token
    // 账号已建、Passkey 还没绑：说明向导停在第二步（换了设备、清了 Cookie 等）。
    // 直接从第二步接上，不用再走一遍「创建账号」——那一步这时只会 409。
    if (status.initialized && !status.has_passkey) {
      step.value = 'passkey'
    }
  } catch {
    // 拿不到状态不影响初始化本身，真有问题提交时会报出来
  }
})
</script>

<template>
  <div class="setup">
    <div class="setup__panel">
      <h1 class="setup__title">初始化站点</h1>
      <ol class="steps">
        <li :class="{ 'is-active': step === 'account' }">1 账号与密码</li>
        <li :class="{ 'is-active': step === 'passkey' }">2 注册 Passkey</li>
        <li :class="{ 'is-active': step === 'totp' }">3 绑定 TOTP</li>
        <li :class="{ 'is-active': step === 'recovery' }">4 保存恢复码</li>
      </ol>

      <p v-if="error" class="alert">{{ error }}</p>

      <!-- 1 创建账号与密码 -->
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
          <input v-model="displayName" class="field__input" type="text" placeholder="清辞" />
        </label>
        <label v-if="requiresToken" class="field">
          <span class="field__label">引导口令</span>
          <input
            v-model="setupToken"
            class="field__input"
            type="password"
            autocomplete="off"
            placeholder="部署时写进 .env 的 SETUP_TOKEN"
          />
          <span class="field__hint">
            防止刚部署、还没建账号的实例被陌生人抢先占为己有。建完账号即可从 .env 删掉。
          </span>
        </label>
        <label class="field">
          <span class="field__label">密码</span>
          <input
            v-model="password"
            class="field__input"
            type="password"
            autocomplete="new-password"
            :placeholder="`至少 ${MIN_PASSWORD_LENGTH} 位`"
          />
        </label>
        <label class="field">
          <span class="field__label">确认密码</span>
          <input
            v-model="passwordConfirm"
            class="field__input"
            type="password"
            autocomplete="new-password"
          />
        </label>
        <p v-if="passwordMismatch" class="hint hint--error">两次输入的密码不一致</p>
        <p class="section__hint">
          密码用于「密码 + 动态码」这条登录路径。不强制大小写数字符号混合，但会拒绝
          常见弱口令、与用户名相同、以及纯顺序或重复字符。
        </p>
        <button
          class="button button--md button--primary"
          type="button"
          :disabled="busy || !canCreateAccount"
          @click="submitAccount"
        >
          {{ busy ? '创建中…' : '创建账号' }}
        </button>
      </section>

      <!-- 2 注册 Passkey（必需） -->
      <section v-else-if="step === 'passkey'" class="section">
        <p class="section__hint">
          <strong>这一步不可跳过。</strong>Passkey 是免二次因子的登录方式，也是忘记密码时的
          主要退路。建议注册完再补一枚第二台设备，防止单设备丢失。
        </p>
        <p v-if="!webAuthnAvailable" class="alert">
          当前浏览器不支持 WebAuthn，无法注册 Passkey。请改用支持 Passkey 的浏览器
          （Chrome / Edge / Safari / Firefox 均可）后重新进入本页。
        </p>
        <label class="field">
          <span class="field__label">设备别名</span>
          <input v-model="deviceName" class="field__input" type="text" />
        </label>
        <p v-if="passkeyCount" class="ok">已注册 {{ passkeyCount }} 枚 Passkey</p>
        <div class="actions">
          <button
            class="button button--md button--primary"
            type="button"
            :disabled="busy || !webAuthnAvailable"
            @click="registerPasskey"
          >
            {{ busy ? '等待设备确认…' : passkeyCount ? '再注册一枚' : '注册 Passkey' }}
          </button>
          <button
            class="button button--md"
            type="button"
            :disabled="busy || passkeyCount === 0"
            @click="goToTotpStep"
          >
            下一步：绑定 TOTP
          </button>
        </div>
      </section>

      <!-- 3 绑定 TOTP（可跳过） -->
      <section v-else-if="step === 'totp'" class="section">
        <p class="section__hint">
          可选。绑定后，用密码登录时会额外要求一次动态码（Passkey 登录不受影响）。
          跳过的话，密码就是这条路径的唯一凭据。
        </p>
        <TotpBindPanel @bound="onTotpBound" />
        <div class="actions">
          <button class="button button--md" type="button" :disabled="busy" @click="skipTotp">
            暂时跳过，直接进入后台
          </button>
        </div>
      </section>

      <!-- 4 恢复码 -->
      <section v-else class="section">
        <p class="section__hint">
          以下 8 组恢复码<strong>仅显示这一次</strong>。当 Passkey 与验证器都不可用时，可用其中一组登录。
          请立即保存到密码管理器或离线位置。
        </p>
        <ul class="codes">
          <li v-for="code in recoveryCodes" :key="code">{{ code }}</li>
        </ul>
        <div class="actions">
          <button class="button button--md" type="button" @click="copyRecoveryCodes">复制全部</button>
        </div>
        <label class="confirm">
          <input v-model="savedConfirmed" type="checkbox" />
          <span>我已妥善保存这些恢复码</span>
        </label>
        <button
          class="button button--md button--primary"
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
  padding: var(--space-8);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  background: var(--color-surface-modal);
  box-shadow: var(--shadow-modal);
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
  color: var(--color-text-muted);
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
}

.field__input {
  width: 100%;
  padding: 0.5rem 0.7rem;
  font-size: 0.875rem;
}

.actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.75rem;
}

.alert {
  margin: 0;
  padding: 0.6rem 0.8rem;
  font-size: 0.8125rem;
}

.ok {
  margin: 0;
  font-size: 0.8125rem;
  color: var(--color-ok);
}

.codes {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 0.5rem;
  margin: 0;
  padding: 0.9rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius);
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
