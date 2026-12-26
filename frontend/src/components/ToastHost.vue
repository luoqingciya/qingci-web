<script setup lang="ts">
/**
 * 全局浮层提示渲染器（配合 `composables/useToast.ts`）。
 *
 * 挂在 `App.vue` 根部，全站唯一实例。浮在右上角、**不参与文档流**，
 * 所以提示出现与消失都不会挤动页面上的任何元素。
 *
 * 每条自己计时消失；`error` 停留更久，因为用户往往需要读完才知道怎么办。
 */
import { shallowRef, watch } from 'vue'
import { activeToasts, dismissToast, pauseToast, type ToastItem } from '../composables/useToast'

// showModal() 把其余页面置为不可交互，再高的 z-index 也无法覆盖原生对话框。
// 只在显示消息期间跟随当前对话框，关窗后仍可操作撤销等按钮。
const target = shallowRef<HTMLElement>(document.body)
watch(() => activeToasts.value.length > 0, (visible, _, onCleanup) => {
  if (!visible) {
    target.value = document.body
    return
  }
  function syncTarget() {
    const dialogs = document.querySelectorAll<HTMLDialogElement>('dialog[open]')
    target.value = document.activeElement?.closest<HTMLDialogElement>('dialog[open]')
      ?? dialogs[dialogs.length - 1] ?? document.body
  }
  syncTarget()
  const observer = new MutationObserver(changes => {
    // 切页时 Vue 可能直接移除整个弹窗。忽略列表更新等无关的 DOM 变动。
    if (!target.value.isConnected || changes.some(c => c.type === 'attributes' && c.target instanceof HTMLDialogElement)) {
      syncTarget()
    }
  })
  observer.observe(document.body, { subtree: true, attributes: true, attributeFilter: ['open'], childList: true })
  onCleanup(() => observer.disconnect())
}, { immediate: true })

function runAction(item: ToastItem): void {
  if (!activeToasts.value.some(entry => entry.id === item.id)) return
  dismissToast(item.id)
  item.action?.handler()
}
</script>

<template>
  <!--
    实时区域放在**每条提示**上，不放在容器上：
    错误要用 role="alert"（立即播报），成功用 role="status"（等当前朗读结束）。
    容器再套一层 aria-live 的话，错误提示会被播报两次。
  -->
  <Teleport :to="target">
    <div class="toasts">
      <TransitionGroup name="toast">
        <div
          v-for="item in activeToasts"
          :key="item.id"
          class="toast"
          @mouseenter="pauseToast(item.id, 'hover', true)"
          @mouseleave="pauseToast(item.id, 'hover', false)"
          @focusin="pauseToast(item.id, 'focus', true)"
          @focusout="pauseToast(item.id, 'focus', false)"
          :class="`toast--${item.tone}`"
          :role="item.tone === 'error' ? 'alert' : 'status'"
        >
          <span v-if="item.onExpire" aria-hidden="true" class="countdown" :style="{ animationDuration: item.duration + 'ms' }" />
          <span class="toast__text">{{ item.message }}</span>
          <button
            v-if="item.action"
            class="toast__action"
            type="button"
            @click="runAction(item)"
          >
            {{ item.action.label }}
          </button>
          <button
            v-if="!item.onExpire"
            class="toast__close"
            type="button"
            aria-label="关闭提示"
            @click="dismissToast(item.id)"
          >
            ×
          </button>
        </div>
      </TransitionGroup>
    </div>
  </Teleport>
</template>

<style scoped>
.toast { position: relative; }
.countdown {
  position: absolute;
  inset: auto .5rem 0;
  height: 2px;
  background: currentColor;
  transform-origin: left;
  animation: countdown linear forwards;
}
.toast:hover .countdown, .toast:focus-within .countdown { animation-play-state: paused; }
@keyframes countdown { to { transform: scaleX(0); } }
@media (prefers-reduced-motion: reduce) { .countdown { display: none; } }

.toasts {
  position: fixed;
  top: 1rem;
  right: 1rem;
  /* 高于 DialogHost 与 ImageLightbox：对话框与灯箱打开时提示也要看得见 */
  z-index: var(--z-toast, 90);
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
  width: min(22rem, calc(100vw - 2rem));
  /* 容器不接收点击，只有每条自己接收——否则会挡住右上角的页面内容 */
  pointer-events: none;
}

.toast {
  display: flex;
  align-items: flex-start;
  gap: 0.5rem;
  padding: var(--space-3) var(--space-3) var(--space-3) var(--space-4);
  border-radius: var(--radius-md);
  background: var(--color-surface-elevated);
  border: 1px solid var(--color-border);
  border-left-width: 3px;
  box-shadow: var(--shadow-popover);
  color: var(--color-text);
  font-size: 0.875rem;
  line-height: 1.5;
  pointer-events: auto;
}

.toast--success {
  border-left-color: var(--color-ok);
}

.toast--error {
  border-left-color: var(--color-danger);
}

.toast__text {
  flex: 1;
  word-break: break-word;
}

/* 撤销等可点击操作。放在关闭按钮左侧，用主色提示「这是能点的」。 */
.toast__action {
  flex: 0 0 auto;
  align-self: center;
  padding: 0.25rem 0.6rem;
  border: 1px solid var(--color-accent-border);
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--color-accent);
  font-size: 0.8125rem;
  font-weight: 500;
  cursor: pointer;
  transition: background 0.16s ease;
}

.toast__action:hover {
  background: var(--color-accent-soft);
}

.toast__close {
  flex: 0 0 auto;
  padding: 0 0.35rem;
  background: none;
  border: none;
  color: var(--color-text-dim);
  font-size: 1.1rem;
  line-height: 1.2;
  cursor: pointer;
}

.toast__close:hover {
  color: var(--color-text);
}

.toast-enter-active,
.toast-leave-active {
  transition: opacity 0.18s ease, transform 0.18s ease;
}

.toast-enter-from,
.toast-leave-to {
  opacity: 0;
  transform: translateX(0.75rem);
}

.toast-move {
  transition: transform 0.18s ease;
}

/* 尊重「减少动态效果」偏好 */
@media (prefers-reduced-motion: reduce) {
  .toast-enter-active,
  .toast-leave-active,
  .toast-move {
    transition: none;
  }
}
</style>
