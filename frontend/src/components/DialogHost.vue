<script setup lang="ts">
/**
 * 全局对话框渲染器（配合 `composables/useDialog.ts`）。
 *
 * 挂在 `App.vue` 根部，全站唯一实例。带：
 * - 焦点陷阱（Tab 循环）与首次自动聚焦，键盘可完整操作；
 * - `Esc` 取消、`Enter` 确认（多行输入时 Enter 换行，需 Ctrl/⌘+Enter）；
 * - 遮罩滚动锁定、点击遮罩取消（可关）；
 * - 危险操作按钮用 danger 色。
 */
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'

import {
  activeDialog,
  dialogQueueLength,
  isDialogConfirmDisabled,
  settleDialog,
  validateDialogFields,
  type DialogField,
} from '../composables/useDialog'

const dialogRef = ref<HTMLElement | null>(null)
const firstFieldRef = ref<HTMLInputElement | HTMLTextAreaElement | null>(null)

/** 字段当前值（打开新对话框时重置）。 */
const values = ref<Record<string, string>>({})
const fieldErrors = ref<Record<string, string>>({})

const options = computed(() => activeDialog.value?.options ?? null)
const tone = computed(() => options.value?.tone ?? 'default')
const isDanger = computed(() => tone.value === 'danger')

function fieldInputRef(el: unknown, index: number): void {
  if (index === 0) firstFieldRef.value = el as HTMLInputElement | HTMLTextAreaElement | null
}

/** 打开新对话框时初始化字段值并聚焦；关闭时把焦点还给触发它的元素。 */
let previousFocus: HTMLElement | null = null

watch(
  () => activeDialog.value,
  async (item) => {
    document.body.style.overflow = item ? 'hidden' : ''
    if (!item) {
      // 焦点归还：否则关闭后焦点落在 <body>，键盘用户要重新 Tab 一遍
      await nextTick()
      const target = previousFocus
      previousFocus = null
      if (target && document.contains(target)) target.focus()
      return
    }
    // 只有第一层对话框记录来源焦点（排队弹窗不应覆盖它）
    previousFocus ??= document.activeElement as HTMLElement | null
    const next: Record<string, string> = {}
    for (const field of item.options.fields ?? []) next[field.key] = field.value ?? ''
    values.value = next
    fieldErrors.value = {}
    await nextTick()
    if (item.options.fields?.length) {
      firstFieldRef.value?.focus()
      firstFieldRef.value?.select?.()
    } else {
      const cancel = isDanger.value ? dialogRef.value?.querySelector<HTMLButtonElement>('[data-cancel]') : null
      const focusTarget = cancel ?? dialogRef.value
      focusTarget?.focus()
    }
  },
  { immediate: true },
)

const confirmDisabled = computed(() => isDialogConfirmDisabled(options.value, values.value))

function validateFields(): boolean {
  const errors = validateDialogFields(options.value, values.value)
  fieldErrors.value = errors
  return Object.keys(errors).length === 0
}

function onConfirm(): void {
  const item = activeDialog.value
  if (!item || confirmDisabled.value) return
  if (item.options.fields?.length) {
    if (!validateFields()) return
    settleDialog({ ...values.value })
    return
  }
  settleDialog(true)
}

function onCancel(): void {
  const item = activeDialog.value
  if (!item) return
  if (item.kind === 'alert') {
    settleDialog(true)
    return
  }
  settleDialog(item.kind === 'form' ? null : false)
}

function onOverlayClick(event: MouseEvent): void {
  if (event.target === event.currentTarget) onCancel()
}

/** 焦点陷阱：Tab 在对话框内循环。 */
function focusables(): HTMLElement[] {
  const root = dialogRef.value
  if (!root) return []
  return Array.from(
    root.querySelectorAll<HTMLElement>(
      'button:not([disabled]), input:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
    ),
  )
}

function onKeydown(event: KeyboardEvent): void {
  if (!activeDialog.value) return

  // 中文 / 日文输入法选词时按回车，key 同样是 Enter，但那是「上屏」不是「提交」。
  // 不排除会在选词瞬间把整个表单提交掉（keyCode 229 是 IME 处理中的兼容标记）。
  if (event.isComposing || event.keyCode === 229) return

  if (event.key === 'Escape') {
    event.preventDefault()
    onCancel()
    return
  }

  const multiline = options.value?.fields?.some((f) => f.multiline)
  const isEnter = event.key === 'Enter'
  // 焦点在按钮上时**放行原生行为**：Tab 到「取消」再回车必须执行取消。
  // 早期实现挂在捕获阶段且无条件 onConfirm()，于是「取消」按钮的回车
  // 反而执行了删除——这是最危险的一处键盘交互 bug。
  const onButton = event.target instanceof HTMLButtonElement
  if (isEnter && !onButton && (!multiline || event.ctrlKey || event.metaKey)) {
    event.preventDefault()
    onConfirm()
    return
  }

  if (event.key === 'Tab') {
    const list = focusables()
    if (list.length === 0) return
    const first = list[0]
    const last = list[list.length - 1]
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault()
      last.focus()
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault()
      first.focus()
    }
  }
}

onMounted(() => window.addEventListener('keydown', onKeydown, true))
onUnmounted(() => {
  window.removeEventListener('keydown', onKeydown, true)
  document.body.style.overflow = ''
})

function fieldError(key: string): string | undefined {
  return fieldErrors.value[key]
}

const FIELDS = computed<DialogField[]>(() => [...(options.value?.fields ?? [])])
</script>

<template>
  <div v-if="options" class="overlay" @click="onOverlayClick">
    <div
      ref="dialogRef"
      class="dialog"
      role="dialog"
      aria-modal="true"
      :aria-label="options.title"
      :aria-describedby="options.message ? 'dialog-description' : undefined"
      tabindex="-1"
      :class="{ 'dialog--danger': isDanger }"
    >
      <h2 class="dialog__title">{{ options.title }}</h2>
      <p v-if="options.message" id="dialog-description" class="dialog__message">{{ options.message }}</p>

      <div v-if="FIELDS.length" class="dialog__fields">
        <label v-for="(field, index) in FIELDS" :key="field.key" class="dialog__field">
          <span v-if="field.label" class="dialog__label">{{ field.label }}</span>
          <textarea
            v-if="field.multiline"
            :ref="(el) => fieldInputRef(el, index)"
            v-model="values[field.key]"
            :aria-invalid="!!fieldError(field.key)"
            :aria-describedby="fieldError(field.key) ? 'dialog-error-' + index : undefined"
            class="field__input dialog__textarea"
            rows="3"
            :placeholder="field.placeholder"
            @input="delete fieldErrors[field.key]"
          />
          <input
            v-else
            :ref="(el) => fieldInputRef(el, index)"
            v-model="values[field.key]"
            :aria-invalid="!!fieldError(field.key)"
            :aria-describedby="fieldError(field.key) ? 'dialog-error-' + index : undefined"
            class="field__input"
            :type="field.secret ? 'password' : 'text'"
            :inputmode="field.inputmode"
            :maxlength="field.maxlength"
            :autocomplete="field.secret ? 'current-password' : 'off'"
            :placeholder="field.placeholder"
            @input="delete fieldErrors[field.key]"
          />
          <span v-if="fieldError(field.key)" :id="'dialog-error-' + index" role="alert" class="dialog__field-error">
            {{ fieldError(field.key) }}
          </span>
        </label>
      </div>

      <div class="dialog__actions">
        <button
          v-if="activeDialog?.kind !== 'alert'"
          class="button button--sm"
          type="button"
          data-cancel @click="onCancel"
        >
          {{ options.cancelText ?? '取消' }}
        </button>
        <button
          class="button button--sm button--primary"
          :class="{ 'button--danger': isDanger }"
          type="button"
          :disabled="confirmDisabled"
          @click="onConfirm"
        >
          {{ options.confirmText ?? (activeDialog?.kind === 'alert' ? '知道了' : '确定') }}
        </button>
      </div>

      <p v-if="dialogQueueLength > 0" class="dialog__queue">
        还有 {{ dialogQueueLength }} 个对话框排队
      </p>
    </div>
  </div>
</template>

<style scoped>
.overlay {
  position: fixed;
  inset: 0;
  z-index: var(--z-dialog, 70);
  display: flex;
  align-items: flex-start;
  justify-content: center;
  /* 小屏 + 长表单时对话框会超出视口，遮罩必须可滚动，否则底部按钮点不到 */
  overflow-y: auto;
  padding: 14vh 1.25rem 2rem;
  background: rgba(6, 5, 14, 0.6);
  backdrop-filter: blur(4px);
  animation: overlay-in 0.16s ease-out;
}

@media (max-height: 40rem) {
  .overlay {
    padding-top: 1.5rem;
  }
}

@keyframes overlay-in {
  from {
    opacity: 0;
  }
}

.dialog {
  width: 100%;
  max-width: 28rem;
  padding: var(--space-6);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  background: var(--color-surface-modal);
  background-image: linear-gradient(
    180deg,
    var(--color-sheen) 0%,
    rgba(255, 255, 255, 0) 40%
  );
  box-shadow: var(--shadow-modal);
  animation: dialog-in 0.2s cubic-bezier(0.2, 0.9, 0.3, 1.1);
}

@keyframes dialog-in {
  from {
    opacity: 0;
    transform: translateY(-10px) scale(0.98);
  }
}

.dialog--danger {
  border-color: var(--color-danger-soft);
}

.dialog__title {
  margin: 0 0 0.6rem;
  font-size: 1.0625rem;
  font-weight: 600;
}

.dialog--danger .dialog__title {
  color: var(--color-danger);
}

.dialog__message {
  margin: 0 0 1rem;
  font-size: 0.875rem;
  line-height: 1.7;
  color: var(--color-text-muted);
  white-space: pre-wrap;
}

.dialog__fields {
  display: flex;
  flex-direction: column;
  gap: 0.85rem;
  margin-bottom: 1rem;
}

.dialog__field {
  display: flex;
  flex-direction: column;
  gap: 0.35rem;
}

.dialog__label {
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}

.dialog__textarea {
  resize: vertical;
  font-family: inherit;
  line-height: 1.7;
}

.dialog__field-error {
  font-size: 0.75rem;
  color: var(--color-danger);
}

.dialog__actions {
  display: flex;
  justify-content: flex-end;
  gap: 0.6rem;
}

/* 危险按钮与主按钮同形（渐变实底 + 深字），色相用砖红。
   此前是改版前樱粉体系的 #ff8fae→#ff7c9c，在黑金主题的确认对话框里
   是全站唯一残留的高饱和粉色。 */
.button--danger {
  border-color: transparent;
  background: linear-gradient(120deg, #c9686f 0%, #e08a8f 100%);
  color: #2a1214;
  box-shadow: 0 10px 24px rgba(201, 104, 111, 0.22);
}

/* 必须补上 hover：global.css 的 `.button--danger:hover:not(:disabled)`
   特异性高于此处的 scoped 规则，不覆盖的话悬停瞬间会由实红变透明空心框。 */
.dialog .button--danger:hover:not(:disabled) {
  border-color: transparent;
  background: linear-gradient(120deg, #d4767d 0%, #e89a9f 100%);
  color: #2a1214;
  filter: none;
  box-shadow: 0 12px 28px rgba(201, 104, 111, 0.3);
}

.dialog__queue {
  margin: 0.75rem 0 0;
  font-size: 0.6875rem;
  color: var(--color-text-muted);
  text-align: right;
  opacity: 0.75;
}
</style>
