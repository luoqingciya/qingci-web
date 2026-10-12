<script setup lang="ts">
/**
 * TOTP 绑定面板。
 *
 * 初始化引导与后台安全设置共用同一份实现，避免安全关键流程出现两份代码。
 * 绑定成功后把恢复码通过 `bound` 事件交给调用方展示。
 */
import QRCode from 'qrcode'
import { onMounted, ref } from 'vue'

import { beginTotpSetup, confirmTotp } from '../api/auth'

const emit = defineEmits<{ bound: [codes: string[]] }>()

const secret = ref('')
const qrDataUrl = ref('')
const code = ref('')
const busy = ref(false)
const error = ref<string | null>(null)

async function start(): Promise<void> {
  busy.value = true
  error.value = null
  try {
    const data = await beginTotpSetup()
    secret.value = data.secret
    qrDataUrl.value = await QRCode.toDataURL(data.otpauth_uri, {
      margin: 1,
      width: 220,
    })
  } catch (err) {
    error.value = err instanceof Error ? err.message : 'TOTP 初始化失败'
  } finally {
    busy.value = false
  }
}

async function submit(): Promise<void> {
  busy.value = true
  error.value = null
  try {
    const data = await confirmTotp(code.value.trim())
    emit('bound', data.recovery_codes)
  } catch (err) {
    error.value = err instanceof Error ? err.message : '验证码校验失败'
  } finally {
    busy.value = false
  }
}

onMounted(start)
</script>

<template>
  <div class="totp-bind">
    <p class="hint">
      用验证器 App（Google Authenticator、1Password、Bitwarden 等）扫描二维码，
      或手动输入下方密钥。
    </p>

    <p v-if="error" class="alert">{{ error }}</p>

    <div class="body">
      <img v-if="qrDataUrl" class="qr" :src="qrDataUrl" alt="TOTP 二维码" />
      <div class="secret">
        <span class="label">手动输入密钥</span>
        <code>{{ secret || '生成中…' }}</code>
      </div>
    </div>

    <label class="field">
      <span class="label">验证器中的 6 位动态码</span>
      <input
        v-model="code"
        class="input"
        type="text"
        inputmode="numeric"
        maxlength="8"
        placeholder="000000"
      />
    </label>

    <button
      class="button"
      type="button"
      :disabled="busy || code.trim().length < 6"
      @click="submit"
    >
      {{ busy ? '处理中…' : '确认绑定' }}
    </button>
  </div>
</template>

<style scoped>
.totp-bind {
  display: flex;
  flex-direction: column;
  gap: 1rem;
}

.hint {
  margin: 0;
  font-size: 0.8125rem;
  line-height: 1.7;
  color: var(--color-text-muted);
}

.body {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 1.25rem;
}

.qr {
  width: 11rem;
  padding: 0.5rem;
  border-radius: 0.5rem;
  background: #fff;
}

.secret {
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
}

.secret code {
  padding: 0.4rem 0.6rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  font-size: 0.875rem;
  letter-spacing: 0.08em;
  word-break: break-all;
}

.field {
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
}

.label {
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}

.input {
  width: 100%;
  padding: 0.5rem 0.7rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: rgba(255, 255, 255, 0.03);
  color: var(--color-text);
  font-size: 0.9375rem;
  letter-spacing: 0.08em;
}

.input:focus {
  outline: none;
  border-color: var(--color-accent);
}

.button {
  align-self: flex-start;
  padding: 0.5rem 1.1rem;
  border: 1px solid var(--color-accent);
  border-radius: 0.375rem;
  background: transparent;
  color: var(--color-accent);
  font-size: 0.875rem;
  cursor: pointer;
}

.button:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

.alert {
  margin: 0;
  padding: 0.6rem 0.8rem;
  border: 1px solid rgba(247, 118, 142, 0.5);
  border-radius: 0.375rem;
  font-size: 0.8125rem;
  color: #f7768e;
}
</style>
