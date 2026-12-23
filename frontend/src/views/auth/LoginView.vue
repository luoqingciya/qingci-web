<script setup lang="ts">
import { moveTabFocus } from '../../utils/tabKeys'
/**
 * 后台登录（规划书 6.2，流程见附录 A D50）。
 *
 * 两条**独立**的登录路径，由顶部标签切换：
 *
 * 1. **Passkey**：断言通过即签发会话，不再要求动态码；
 * 2. **密码**：已绑 TOTP 则继续要求第二因子（动态码或恢复码），未绑则直接通过。
 *
 * 单账号体系，两条路径都不需要输入用户名。
 */
import AdminHorizon from '../../components/AdminHorizon.vue'
import { Eye, EyeOff, Fingerprint, KeyRound } from '@lucide/vue'
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'

import {
  beginPasskeyLogin,
  finishPasskeyLogin,
  loginWithPassword,
  verifyRecoveryCode,
  verifyTotp,
} from '../../api/auth'
import { getAssertion, describePasskeyError, isWebAuthnAvailable } from '../../composables/usePasskey'
import { setPageMeta } from '../../composables/usePageMeta'
import { useAuthStore } from '../../stores/auth'
import { areaPath } from '../../utils/nav'

const route = useRoute()
const router = useRouter()
const auth = useAuthStore()

type Method = 'passkey' | 'password'
type Phase = 'credential' | 'second-factor'

const webAuthnAvailable = isWebAuthnAvailable()
const method = ref<Method>(webAuthnAvailable ? 'passkey' : 'password')
const phase = ref<Phase>('credential')
const useRecoveryCode = ref(false)
const password = ref('')
const revealPassword = ref(false)
const code = ref('')
const passwordInput = ref<HTMLInputElement | null>(null)
/** 2FA 输入框：进入第二步时自动聚焦，输入满 6 位按回车直接提交 */
const codeInput = ref<HTMLInputElement | null>(null)
const busy = ref(false)
const error = ref<string | null>(null)

const redirectTarget = computed(() => {
  const target = route.query.redirect
  if (
    typeof target === 'string' &&
    target.startsWith('/') &&
    !target.startsWith('//') &&
    !target.startsWith('/\\')
  ) {
    return target
  }
  return areaPath('admin')
})

const secondFactorLabel = computed(() =>
  useRecoveryCode.value ? '恢复码' : '验证器动态码',
)

function resetState(): void {
  error.value = null
  phase.value = 'credential'
  useRecoveryCode.value = false
  revealPassword.value = false
  password.value = ''
  code.value = ''
  auth.setPendingToken(null)
}

function switchMethod(next: Method): void {
  if (busy.value) return
  method.value = next
  resetState()
  if (next === 'password') {
    void nextTick(() => passwordInput.value?.focus())
  }
}

async function loginWithPasskey(): Promise<void> {
  error.value = null
  busy.value = true
  try {
    const { publicKey, state } = await beginPasskeyLogin()
    const credential = await getAssertion(publicKey)
    // Passkey 是完整的一条路径：返回 authenticated 即可直接进后台
    await finishPasskeyLogin({ credential, state })
    await auth.refreshUser()
    await router.replace(redirectTarget.value)
  } catch (err) {
    error.value = describePasskeyError(err)
  } finally {
    busy.value = false
  }
}

async function submitPassword(): Promise<void> {
  if (busy.value || password.value.length === 0) return
  error.value = null
  busy.value = true
  try {
    const result = await loginWithPassword({ password: password.value })
    if (result.status === 'totp_required') {
      auth.setPendingToken(result.pending_token)
      phase.value = 'second-factor'
      return
    }
    await auth.refreshUser()
    await router.replace(redirectTarget.value)
  } catch (err) {
    error.value = err instanceof Error ? err.message : '登录失败'
  } finally {
    busy.value = false
  }
}

async function submitSecondFactor(): Promise<void> {
  if (busy.value || code.value.trim().length < 4) return
  const token = auth.pendingToken
  if (!token) {
    error.value = '第二因子会话已失效，请重新登录'
    phase.value = 'credential'
    return
  }
  error.value = null
  busy.value = true
  try {
    if (useRecoveryCode.value) {
      await verifyRecoveryCode(token, code.value.trim())
    } else {
      await verifyTotp(token, code.value.trim())
    }
    await auth.completeSecondFactor()
    await router.replace(redirectTarget.value)
  } catch (err) {
    error.value = err instanceof Error ? err.message : '校验失败'
  } finally {
    busy.value = false
  }
}

function toggleSecondFactorMode(): void {
  if (busy.value) return
  useRecoveryCode.value = !useRecoveryCode.value
  code.value = ''
  error.value = null
  void nextTick(() => codeInput.value?.focus())
}

function backToCredential(): void {
  phase.value = 'credential'
  useRecoveryCode.value = false
  code.value = ''
  error.value = null
  auth.setPendingToken(null)
}

onMounted(() => {
  setPageMeta({ title: '登录 · 清辞' })
  if (method.value === 'password') {
    void nextTick(() => passwordInput.value?.focus())
  }
})

// 第二步出现时把焦点放到动态码上：这一屏只有一个输入框，
// 还要用户先点一下才能打字，属于纯粹的浪费。
watch(
  () => phase.value,
  (value) => {
    if (value !== 'second-factor') return
    void nextTick(() => codeInput.value?.focus())
  },
)
</script>

<template>
  <div class="login">
    <div class="login__panel">
      <div class="login__sky"><AdminHorizon /></div>
      <h1 class="login__title">登录后台</h1>

      <div v-if="phase === 'credential'" class="tabs" :class="{ password: method === 'password' }" role="tablist" aria-label="登录方式" @keydown="moveTabFocus">
        <button
          class="tabs__item"
          :class="{ 'is-active': method === 'passkey' }"
          type="button"
          role="tab"
          :aria-selected="method === 'passkey'"
          :tabindex="method === 'passkey' ? 0 : -1"
          @click="switchMethod('passkey')"
        >
          <Fingerprint :size="17" aria-hidden="true" /> Passkey
        </button>
        <button
          class="tabs__item"
          :class="{ 'is-active': method === 'password' }"
          type="button"
          role="tab"
          :aria-selected="method === 'password'"
          :tabindex="method === 'password' ? 0 : -1"
          @click="switchMethod('password')"
        >
          <KeyRound :size="17" aria-hidden="true" /> 密码登录
        </button>
      </div>

      <p v-if="error" class="alert" id="login-error" role="alert">{{ error }}</p>

      <!-- Passkey -->
      <section v-if="phase === 'credential' && method === 'passkey'" class="section">
        <p class="section__hint">
          用已注册的 Passkey 验证身份。设备确认后即可进入，无需再输动态码。
        </p>
        <p v-if="!webAuthnAvailable" class="alert">
          当前浏览器不支持 WebAuthn。请改用「密码登录」，或换一个支持 Passkey 的浏览器。
        </p>
        <button
          class="button button--md button--primary"
          type="button"
          :disabled="busy || !webAuthnAvailable"
          @click="loginWithPasskey"
        >
          {{ busy ? '等待设备确认…' : '使用 Passkey 登录' }}
        </button>
      </section>

      <!-- 密码 -->
      <form v-else-if="phase === 'credential'" class="section" @submit.prevent="submitPassword">
        <p class="section__hint">
          输入管理员密码。若已绑定验证器，下一步还会要求一次动态码。
        </p>
        <div class="field">
          <label for="login-password" class="field__label">密码</label>
          <div class="credential">
            <input id="login-password" ref="passwordInput" v-model="password" class="field__input"
              :type="revealPassword ? 'text' : 'password'" autocomplete="current-password" required
              :aria-invalid="!!error" :aria-describedby="error ? 'login-error' : undefined" />
            <button type="button" class="reveal" :aria-label="revealPassword ? '隐藏密码' : '显示密码'"
              @click="revealPassword = !revealPassword">
              <component :is="revealPassword ? EyeOff : Eye" :size="18" aria-hidden="true" />
            </button>
          </div>
        </div>
        <button
          class="button button--md button--primary"
          type="submit"
          :disabled="busy || password.length === 0"
        >
          {{ busy ? '登录中…' : '登录' }}
        </button>
      </form>

      <!-- 第二因子 -->
      <form v-else class="section" @submit.prevent="submitSecondFactor">
        <p class="section__hint">
          密码已通过。请输入{{ secondFactorLabel }}完成登录。
        </p>
        <label class="field">
          <span class="field__label">{{ secondFactorLabel }}</span>
          <input
            ref="codeInput"
            v-model="code"
            class="field__input"
            type="text"
            :inputmode="useRecoveryCode ? 'text' : 'numeric'"
            :placeholder="useRecoveryCode ? 'XXXX-XXXX' : '000000'"
            maxlength="32"
            autocomplete="one-time-code"
          />
        </label>
        <div class="actions">
          <button
            class="button button--md button--primary"
            type="submit"
            :disabled="busy || code.trim().length < 4"
          >
            {{ busy ? '校验中…' : '确认' }}
          </button>
          <button
            class="link"
            type="button"
            :disabled="busy"
            @click="toggleSecondFactorMode"
          >
            {{ useRecoveryCode ? '改用验证器动态码' : '使用恢复码' }}
          </button>
          <button class="link" type="button" :disabled="busy" @click="backToCredential">返回</button>
        </div>
      </form>
    </div>
  </div>
</template>

<style scoped>
.credential { position:relative; }
.credential input { min-height:2.85rem; padding-right:3rem; }
.reveal { display:grid; place-items:center; position:absolute; right:0; top:0; height:100%; width:2.75rem;
  color:var(--color-text-muted); background:none; border:none; border-radius:var(--radius-sm); cursor:pointer; }
.reveal:hover { color:var(--color-accent); }
.login .tabs__item, .login .button { min-height:44px; }

.login {
  display: flex;
  align-items: center;
  justify-content: center;
  min-height: 100vh;
  padding: 2rem 1.25rem;
}

.login__panel {
  width: 100%;
  max-width: 26rem;
  --inset:clamp(1rem,5vw,2rem);
  padding:var(--inset);
  position:relative;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  background:linear-gradient(145deg, #202330, #161922 72%);
  box-shadow: var(--shadow-modal);
}

.login__sky {
  position:absolute; inset:0 0 auto; border-radius:inherit; height:5.8rem; overflow:hidden; pointer-events:none;
  mask-image:linear-gradient(0deg,transparent,black 25%),linear-gradient(90deg,transparent 25%,black 65%);
  mask-composite:intersect;
}
.login__sky svg { position:absolute; right:0; width:100%; top:0; }
.login__title {
  position:relative;
  min-height:2.75rem;
  display:flex;
  align-items:center;
  margin: 0 0 1.5rem;
  font-size: var(--text-xl);
  font-weight: 600;
  line-height: 1.3;
  letter-spacing: -0.01em;
}

/* 两条登录路径的切换：分段控件，不是胶囊。
   改版前用胶囊 + 主色底纹，与导航、按钮撞形状；现在改成 6px 圆角的分段条，
   选中态用「比槽更亮」的实色，语义上更接近「切换开关」而不是「一排按钮」。 */
.tabs {
  position:relative;
  display: flex;
  gap: var(--space-1);
  margin-bottom: var(--space-5);
  padding: var(--space-1);
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-sm);
  background: var(--color-input);
  box-shadow: var(--shadow-inset);
}

.tabs::before {
  content:""; position:absolute; inset:var(--space-1) auto var(--space-1) var(--space-1);
  width:calc((100% - 3 * var(--space-1)) / 2);
  background:var(--color-surface-strong); border-radius:var(--radius-xs);
  box-shadow:inset 0 0 0 1px var(--color-border), var(--shadow-card);
}
.tabs.password::before { transform:translateX(calc(100% + var(--space-1))); }
.tabs__item {
  position:relative;
  display:flex; align-items:center; justify-content:center; gap:.4rem;
  flex:1; padding:.45rem .1rem;
  border: none;
  border-radius: var(--radius-xs);
  background: none;
  font-size: var(--text-sm);
  color: var(--color-text-muted);
  cursor: pointer;
  transition:
    color 0.16s ease,
    background-color 0.16s ease,
    box-shadow 0.16s ease;
}

.tabs__item:hover {
  color: var(--color-text);
}

.tabs__item.is-active {
  color:var(--color-accent);
  font-weight: 500;
}

.section {
  display: flex;
  flex-direction: column;
  gap: 1rem;
}

.section__hint {
  margin: 0;
  font-size: var(--text-sm);
  line-height: 1.75;
  color: var(--color-text-muted);
}

.field {
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
}

.field__label {
  font-size: var(--text-sm);
}

.actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 1rem;
}

.link:hover {
  text-decoration: underline;
  text-underline-offset: 3px;
}

.alert {
  margin: 0 0 1rem;
  padding: 0.6rem 0.8rem;
  font-size: 0.8125rem;
}
@media(prefers-reduced-motion:no-preference) {
  .login__panel { animation:admin-dialog .36s var(--ease-out); }
  .tabs::before { transition:transform .26s var(--ease-out); }
  .section { animation:admin-rise .23s var(--ease-out); }
}
@media(max-width:24rem) { .tabs__item svg { display:none; } }
</style>
