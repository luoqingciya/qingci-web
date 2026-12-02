<script setup lang="ts">
/**
 * 悬浮「返回顶部」按钮：长页向下滚动超过半屏后出现，点击平滑回到顶部（遵循减少动效偏好）。
 */
import { onMounted, onUnmounted, ref } from 'vue'

import { scrollToTop } from '../utils/scroll'

const SHOW_AFTER_PX = 480
const visible = ref(false)

function onScroll(): void {
  visible.value = window.scrollY > SHOW_AFTER_PX
}

onMounted(() => {
  onScroll()
  window.addEventListener('scroll', onScroll, { passive: true })
})

onUnmounted(() => {
  window.removeEventListener('scroll', onScroll)
})
</script>

<template>
  <Transition name="fade">
    <button
      v-if="visible"
      class="back-to-top"
      type="button"
      aria-label="返回顶部"
      title="返回顶部"
      @click="scrollToTop"
    >
      <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="M12 19V5" />
        <path d="m5 12 7-7 7 7" />
      </svg>
    </button>
  </Transition>
</template>

<style scoped>
.back-to-top {
  position: fixed;
  right: 1.25rem;
  bottom: 1.5rem;
  z-index: var(--z-nav, 30);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 2.5rem;
  height: 2.5rem;
  padding: 0;
  border: 1px solid var(--color-border-strong);
  border-radius: 50%;
  background: var(--color-glass-nav);
  backdrop-filter: blur(var(--glass-blur));
  color: var(--color-text);
  box-shadow: var(--shadow-card);
  cursor: pointer;
  transition:
    border-color 0.2s ease,
    color 0.2s ease,
    transform 0.2s ease;
}

.back-to-top:hover {
  border-color: var(--color-accent-border);
  color: var(--color-accent);
  transform: translateY(-2px);
}

.fade-enter-active,
.fade-leave-active {
  transition: opacity 0.16s ease;
}

.fade-enter-from,
.fade-leave-to {
  opacity: 0;
}

@media (max-width: 48rem) {
  .back-to-top {
    right: 0.85rem;
    bottom: 1rem;
  }
}
</style>
