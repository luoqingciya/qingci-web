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
import { useToast } from '../composables/useToast'

const toast = useToast()

const props = defineProps<{ cancellable?: boolean }>()
const emit = defineEmits<{ bound: [codes: string[]]; cancel: [] }>()

const secret = ref('')
const qrDataUrl = ref('')
const code = ref('')
const codeInput = ref<HTMLInputElement | null>(null)
const busy = ref(false)

async function start(): Promise<void> {
  busy.value = true
  try {
    const data = await beginTotpSetup()
    secret.value = data.secret
    qrDataUrl.value = await QRCode.toDataURL(data.otpauth_uri, {
      margin: 1,
      width: 220,
    })
  } catch (err) {
    toast.error(err instanceof Error ? err.message : 'TOTP 初始化失败')
  } finally {
    busy.value = false
  }
}

async function submit(): Promise<void> {
  busy.value = true
  try {
    const data = await confirmTotp(code.value.trim())
    emit('bound', data.recovery_codes)
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '验证码校验失败')
  } finally {
    busy.value = false
  }
}

onMounted(() => {
  void start()
  // 面板一出现就聚焦：绑定时只有一个输入框，多一次点击没有意义
  codeInput.value?.focus()
})
</script>

<template>
  <div class="totp-bind">
    <p class="hint">
      用验证器 App（Google Authenticator、1Password、Bitwarden 等）扫描二维码，
      或手动输入下方密钥。
    </p>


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
        ref="codeInput"
        v-model="code"
        class="input"
        type="text"
        inputmode="numeric"
        maxlength="8"
        placeholder="000000"
        autocomplete="one-time-code"
        @keydown.enter.prevent="submit"
      />
    </label>

    <div class="actions">
      <button
        class="button button--md button--primary"
        type="button"
        :disabled="busy || code.trim().length < 6"
        @click="submit"
      >
        {{ busy ? '处理中…' : '确认绑定' }}
      </button>
      <button
        v-if="props.cancellable"
        class="button button--md"
        type="button"
        :disabled="busy"
        @click="emit('cancel')"
      >
        取消
      </button>
    </div>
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
  border-radius: var(--radius);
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
  border-radius: var(--radius-sm);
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
  font-size: 0.9375rem;
}

.button {
  align-self: flex-start;
}

.alert {
  margin: 0;
  padding: 0.6rem 0.8rem;
  font-size: 0.8125rem;
}
</style>
