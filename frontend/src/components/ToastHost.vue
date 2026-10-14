<script setup lang="ts">
/**
 * 全局浮层提示渲染器（配合 `composables/useToast.ts`）。
 *
 * 挂在 `App.vue` 根部，全站唯一实例。浮在右上角、**不参与文档流**，
 * 所以提示出现与消失都不会挤动页面上的任何元素。
 *
 * 每条自己计时消失；`error` 停留更久，因为用户往往需要读完才知道怎么办。
 */
import { onUnmounted, watch } from 'vue'

import {
  activeToasts,
  dismissToast,
  TOAST_DURATION,
  type ToastItem,
} from '../composables/useToast'

const timers = new Map<number, number>()

function schedule(item: ToastItem): void {
  if (timers.has(item.id)) return
  const handle = window.setTimeout(() => {
    timers.delete(item.id)
    dismissToast(item.id)
  }, TOAST_DURATION[item.tone])
  timers.set(item.id, handle)
}

// 有新条目就计时；已消失的把计时器收掉，避免残留
watch(
  () => activeToasts.value.map((item) => item.id),
  (ids) => {
    for (const item of activeToasts.value) schedule(item)
    for (const [id, handle] of timers) {
      if (!ids.includes(id)) {
        clearTimeout(handle)
        timers.delete(id)
      }
    }
  },
  { immediate: true },
)

onUnmounted(() => {
  for (const handle of timers.values()) clearTimeout(handle)
  timers.clear()
})
</script>

<template>
  <div class="toasts" role="status" aria-live="polite">
    <TransitionGroup name="toast">
      <div
        v-for="item in activeToasts"
        :key="item.id"
        class="toast"
        :class="`toast--${item.tone}`"
      >
        <span class="toast__text">{{ item.message }}</span>
        <button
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
</template>

<style scoped>
.toasts {
  position: fixed;
  top: 1rem;
  right: 1rem;
  /* 高于 DialogHost 的 60：对话框打开时提示也要看得见 */
  z-index: 70;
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
  padding: 0.6rem 0.5rem 0.6rem 0.75rem;
  border-radius: var(--border-radius-md);
  /* 必须有确定底色：玻璃上的白色描边压在背景图亮处会失效（见 global.css 的说明） */
  background: var(--color-surface-strong);
  border: 1px solid var(--color-border);
  border-left-width: 3px;
  box-shadow: var(--shadow-card);
  color: var(--color-text-primary);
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

.toast__close {
  flex: 0 0 auto;
  padding: 0 0.35rem;
  background: none;
  border: none;
  color: var(--color-text-secondary);
  font-size: 1.1rem;
  line-height: 1.2;
  cursor: pointer;
}

.toast__close:hover {
  color: var(--color-text-primary);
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
