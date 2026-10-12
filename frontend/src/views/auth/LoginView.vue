<script setup lang="ts">
/**
 * 后台登录（规划书 6.2）。
 *
 * Passkey 断言 → 若已绑定 TOTP 则要求第二因子（TOTP 或恢复码）→ 进入后台。
 * 单账号体系，无需输入用户名。
 */
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'

import {
  beginPasskeyLogin,
  finishPasskeyLogin,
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

const phase = ref<'passkey' | 'second-factor'>('passkey')
const useRecoveryCode = ref(false)
const code = ref('')
const busy = ref(false)
const error = ref<string | null>(null)
const webAuthnAvailable = isWebAuthnAvailable()

const redirectTarget = computed(() => {
  const target = route.query.redirect
  return typeof target === 'string' && target ? target : areaPath('admin')
})

const secondFactorLabel = computed(() =>
  useRecoveryCode.value ? '恢复码' : '验证器动态码',
)

async function loginWithPasskey(): Promise<void> {
  error.value = null
  busy.value = true
  try {
    const { publicKey, state } = await beginPasskeyLogin()
    const credential = await getAssertion(publicKey)
    const result = await finishPasskeyLogin({ credential, state })

    if (result.status === 'totp_required') {
      auth.setPendingToken(result.pending_token)
      phase.value = 'second-factor'
      return
    }
    await auth.completeSecondFactor()
    await router.replace(redirectTarget.value)
  } catch (err) {
    error.value = describePasskeyError(err)
  } finally {
    busy.value = false
  }
}

async function submitSecondFactor(): Promise<void> {
  const token = auth.pendingToken
  if (!token) {
    error.value = '第二因子会话已失效，请重新登录'
    phase.value = 'passkey'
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

function backToPasskey(): void {
  phase.value = 'passkey'
  useRecoveryCode.value = false
  code.value = ''
  error.value = null
  auth.setPendingToken(null)
}

onMounted(() => setPageMeta({ title: '登录 · qingci-web' }))
</script>

<template>
  <div class="login">
    <div class="login__panel">
      <h1 class="login__title">登录后台</h1>

      <p v-if="error" class="alert">{{ error }}</p>

      <section v-if="phase === 'passkey'" class="section">
        <p class="section__hint">使用已注册的 Passkey 验证身份。</p>
        <p v-if="!webAuthnAvailable" class="alert">
          当前浏览器不支持 WebAuthn。若你已绑定验证器，可通过恢复码登录。
        </p>
        <button
          class="button button--primary"
          type="button"
          :disabled="busy || !webAuthnAvailable"
          @click="loginWithPasskey"
        >
          {{ busy ? '等待设备确认…' : '使用 Passkey 登录' }}
        </button>
      </section>

      <section v-else class="section">
        <p class="section__hint">
          Passkey 已通过。请输入{{ secondFactorLabel }}完成登录。
        </p>
        <label class="field">
          <span class="field__label">{{ secondFactorLabel }}</span>
          <input
            v-model="code"
            class="field__input"
            type="text"
            :inputmode="useRecoveryCode ? 'text' : 'numeric'"
            :placeholder="useRecoveryCode ? 'XXXX-XXXX' : '000000'"
            maxlength="32"
          />
        </label>
        <div class="actions">
          <button
            class="button button--primary"
            type="button"
            :disabled="busy || code.trim().length < 4"
            @click="submitSecondFactor"
          >
            {{ busy ? '校验中…' : '确认' }}
          </button>
          <button
            class="link"
            type="button"
            @click="
              useRecoveryCode = !useRecoveryCode;
              code = ''
            "
          >
            {{ useRecoveryCode ? '改用验证器动态码' : '使用恢复码' }}
          </button>
          <button class="link" type="button" @click="backToPasskey">返回</button>
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped>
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
}

.login__title {
  margin: 0 0 1.5rem;
  font-size: 1.5rem;
  font-weight: 600;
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
  font-size: 0.9375rem;
  letter-spacing: 0.08em;
}

.field__input:focus {
  outline: none;
  border-color: var(--color-accent);
}

.actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 1rem;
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

.link {
  padding: 0;
  border: none;
  background: none;
  font-size: 0.8125rem;
  color: var(--color-accent);
  cursor: pointer;
}

.link:hover {
  text-decoration: underline;
  text-underline-offset: 3px;
}

.alert {
  margin: 0 0 1rem;
  padding: 0.6rem 0.8rem;
  border: 1px solid rgba(247, 118, 142, 0.5);
  border-radius: 0.375rem;
  font-size: 0.8125rem;
  color: #f7768e;
}
</style>
