<script setup lang="ts">
/**
 * 图片灯箱：点开看大图、左右切换、Esc 关闭。
 *
 * 用 `Teleport` 挂到 `body`——时间线在 `ContentPage` 里，祖先链上有 `overflow` 与
 * 可能的 `transform`，固定定位的遮罩留在原地会被裁剪或错位。
 *
 * 大图用**原图**（网格里用的是缩略图）：点开放大时再看缩略图就没有意义了。
 */
import { nextTick, onBeforeUnmount, onMounted, ref } from 'vue'

const props = defineProps<{
  /** 原图 URL 列表 */
  images: string[]
  /** 当前序号 */
  index: number
}>()

const emit = defineEmits<{
  close: []
  navigate: [index: number]
}>()

const rootRef = ref<HTMLElement | null>(null)
let previousOverflow = ''
/** 打开灯箱前的焦点位置，关闭后归还给它。 */
let restoreFocus: HTMLElement | null = null

function go(delta: number): void {
  const count = props.images.length
  if (count < 2) return
  emit('navigate', (props.index + delta + count) % count)
}

function focusables(): HTMLElement[] {
  const root = rootRef.value
  if (!root) return []
  return Array.from(root.querySelectorAll<HTMLElement>('button:not([disabled])'))
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape') {
    event.preventDefault()
    emit('close')
    return
  }
  if (event.key === 'ArrowLeft') {
    go(-1)
    return
  }
  if (event.key === 'ArrowRight') {
    go(1)
    return
  }
  if (event.key !== 'Tab') return

  // 焦点陷阱：Tab 只在灯箱内部循环，不跑到被遮住的背景页面上
  const list = focusables()
  if (!list.length) return
  const first = list[0]
  const last = list[list.length - 1]
  const active = document.activeElement
  const inside = active instanceof HTMLElement && rootRef.value?.contains(active)
  if (event.shiftKey && (!inside || active === first)) {
    event.preventDefault()
    last.focus()
  } else if (!event.shiftKey && (!inside || active === last)) {
    event.preventDefault()
    first.focus()
  }
}

onMounted(async () => {
  restoreFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null
  window.addEventListener('keydown', onKeydown)
  // 锁住背景滚动：否则滚轮会穿透到时间线上，关掉后位置也乱了
  previousOverflow = document.body.style.overflow
  document.body.style.overflow = 'hidden'
  await nextTick()
  // 打开后把焦点移进灯箱，否则键盘用户仍停在背景内容上
  focusables()[0]?.focus()
})

onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeydown)
  document.body.style.overflow = previousOverflow
  // 关闭后把焦点还给触发的那张图，连续浏览时不会掉回页面顶部
  restoreFocus?.focus()
})
</script>

<template>
  <Teleport to="body">
    <div
      ref="rootRef"
      class="lightbox"
      role="dialog"
      aria-modal="true"
      aria-label="图片预览"
      @click.self="emit('close')"
    >
      <button class="lightbox__close" type="button" aria-label="关闭" @click="emit('close')">
        ×
      </button>

      <button
        v-if="images.length > 1"
        class="lightbox__nav lightbox__nav--prev"
        type="button"
        aria-label="上一张"
        @click.stop="go(-1)"
      >
        ‹
      </button>

      <img class="lightbox__image" :src="images[index]" alt="" @click.stop />

      <button
        v-if="images.length > 1"
        class="lightbox__nav lightbox__nav--next"
        type="button"
        aria-label="下一张"
        @click.stop="go(1)"
      >
        ›
      </button>

      <p v-if="images.length > 1" class="lightbox__counter">
        {{ index + 1 }} / {{ images.length }}
      </p>
    </div>
  </Teleport>
</template>

<style scoped>
.lightbox {
  position: fixed;
  inset: 0;
  z-index: var(--z-lightbox, 80);
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgba(0, 0, 0, 0.86);
  animation: lightbox-in 0.16s ease;
}

@keyframes lightbox-in {
  from {
    opacity: 0;
  }
  to {
    opacity: 1;
  }
}

.lightbox__image {
  max-width: 92vw;
  max-height: 86vh;
  border-radius: var(--radius-sm);
  object-fit: contain;
}

.lightbox__close,
.lightbox__nav {
  position: absolute;
  display: flex;
  align-items: center;
  justify-content: center;
  border: 1px solid var(--color-border);
  border-radius: 50%;
  background: var(--color-surface);
  color: var(--color-text);
  cursor: pointer;
  transition:
    background 0.2s ease,
    border-color 0.2s ease;
}

.lightbox__close:hover,
.lightbox__nav:hover {
  border-color: var(--color-accent);
  background: var(--color-surface-strong);
}

.lightbox__close {
  top: 1rem;
  right: 1rem;
  width: 2.25rem;
  height: 2.25rem;
  font-size: 1.25rem;
  line-height: 1;
}

.lightbox__nav {
  top: 50%;
  width: 2.75rem;
  height: 2.75rem;
  margin-top: -1.375rem;
  font-size: 1.5rem;
  line-height: 1;
}

.lightbox__nav--prev {
  left: 1rem;
}

.lightbox__nav--next {
  right: 1rem;
}

.lightbox__counter {
  position: absolute;
  bottom: 1.25rem;
  margin: 0;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
  font-variant-numeric: tabular-nums;
}

@media (max-width: 34rem) {
  .lightbox__nav {
    width: 2.25rem;
    height: 2.25rem;
    margin-top: -1.125rem;
  }

  .lightbox__nav--prev {
    left: 0.4rem;
  }

  .lightbox__nav--next {
    right: 0.4rem;
  }
}
</style>
