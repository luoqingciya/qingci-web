<script setup lang="ts">
/**
 * 图片灯箱：点开看大图、左右切换、Esc 关闭。
 *
 * 用 `Teleport` 挂到 `body`——时间线在 `ContentPage` 里，祖先链上有 `overflow` 与
 * 可能的 `transform`，固定定位的遮罩留在原地会被裁剪或错位。
 *
 * 大图用**原图**（网格里用的是缩略图）：点开放大时再看缩略图就没有意义了。
 */
import { ChevronLeft, ChevronRight, X, ZoomIn, ZoomOut } from '@lucide/vue'
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'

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
const imgLoading = ref(true)
const imgError = ref(false)
const scale = ref(1)
const x = ref(0)
const y = ref(0)
const picture = ref<HTMLImageElement>()
const dragging = ref(false)
let previousOverflow = ''
let restoreFocus: HTMLElement | null = null
const fingers = new Map<number, { x:number; y:number }>()
let start = { x:0, y:0 }
let origin = { x:0, y:0 }
let pinch = 0
let pinching = false
let moved = false

function setScale(value: number, dx = x.value, dy = y.value) {
  scale.value = Math.min(4, Math.max(1, value))
  const maxX = (picture.value?.clientWidth ?? 0) * (scale.value - 1) / 2
  const maxY = (picture.value?.clientHeight ?? 0) * (scale.value - 1) / 2
  x.value = Math.min(maxX, Math.max(-maxX, dx))
  y.value = Math.min(maxY, Math.max(-maxY, dy))
}
function reset() { setScale(1); fingers.clear(); dragging.value = false }
function go(delta: number) {
  if (props.images.length < 2) return
  reset()
  emit('navigate', (props.index + delta + props.images.length) % props.images.length)
}
function distance() {
  const [a,b] = Array.from(fingers.values())
  return Math.hypot(b.x - a.x, b.y - a.y)
}
function begin(event: PointerEvent) {
  if (event.button !== 0 || imgError.value || imgLoading.value) return
  const stage = event.currentTarget as HTMLElement
  stage.setPointerCapture(event.pointerId)
  fingers.set(event.pointerId, { x:event.clientX, y:event.clientY })
  dragging.value = true
  if (fingers.size === 1) {
    start = { x:event.clientX, y:event.clientY }
    origin = { x:x.value, y:y.value }
    pinching = moved = false
  } else if (fingers.size === 2) {
    pinching = moved = true
    pinch = Math.max(1,distance()) / scale.value
  }
}
function move(event: PointerEvent) {
  if (!fingers.has(event.pointerId)) return
  fingers.set(event.pointerId, { x:event.clientX, y:event.clientY })
  if (fingers.size === 2) return setScale(distance() / pinch)
  if (pinching) return
  const dx = event.clientX - start.x, dy = event.clientY - start.y
  if (Math.hypot(dx,dy) > 6) moved = true
  if (scale.value > 1) setScale(scale.value,origin.x + dx,origin.y + dy)
}
function end(event: PointerEvent) {
  if (!fingers.delete(event.pointerId) || fingers.size) return
  dragging.value = false
  if (pinching || event.type === 'pointercancel') return
  const dx = event.clientX - start.x, dy = event.clientY - start.y
  if (!moved && Math.hypot(dx,dy) < 7) {
    const target = document.elementFromPoint(event.clientX,event.clientY)
    if (target === picture.value) setScale(scale.value === 1 ? 2 : 1)
    else emit('close')
  } else if (scale.value === 1) {
    if (Math.abs(dx) > 45 && Math.abs(dx) > Math.abs(dy)) go(dx < 0 ? 1 : -1)
    else if (dy > 90 && dy > Math.abs(dx)) emit('close')
  }
}

watch(() => props.index, () => {
  imgLoading.value = true
  imgError.value = false
  reset()
})

function focusables(): HTMLElement[] {
  const root = rootRef.value
  if (!root) return []
  return Array.from(root.querySelectorAll<HTMLElement>('button:not([disabled]),a[href]'))
}

function onKeydown(event: KeyboardEvent): void {
  if (event.ctrlKey || event.metaKey || event.altKey) return
  if (event.key === '+' || event.key === '=') setScale(scale.value + .5)
  if (event.key === '-') setScale(scale.value - .5)
  if (event.key === '0') reset()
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
  window.addEventListener('resize', reset)
  // 锁住背景滚动：否则滚轮会穿透到时间线上，关掉后位置也乱了
  previousOverflow = document.body.style.overflow
  document.body.style.overflow = 'hidden'
  await nextTick()
  // 打开后把焦点移进灯箱，否则键盘用户仍停在背景内容上
  focusables()[0]?.focus()
})

onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeydown)
  window.removeEventListener('resize', reset)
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
        <X :size="21" />
      </button>

      <button
        v-if="images.length > 1"
        class="lightbox__nav lightbox__nav--prev"
        type="button"
        aria-label="上一张"
        @click.stop="go(-1)"
      >
        <ChevronLeft />
      </button>

      <div class="lightbox__stage" @pointerdown="begin" @pointermove="move" @pointerup="end"
        @pointercancel="end" @click.self="imgError && emit('close')">
        <p v-if="imgLoading && !imgError" class="lightbox__status">图片加载中…</p>
        <div v-if="imgError" class="lightbox__error" @click.stop>
          <p>图片加载失败</p>
          <a
            class="lightbox__origin"
            :href="images[index]"
            target="_blank"
            rel="noopener noreferrer"
          >
            在新窗口查看原图
          </a>
        </div>
        <img
          v-show="!imgError"
          :key="index" ref="picture" draggable="false"
          class="lightbox__image"
          :class="{ 'is-zoomed':scale > 1, 'is-hidden':imgLoading, dragging }"
          :style="{transform:'translate(' + x + 'px,' + y + 'px) scale(' + scale + ')'}"
          :src="images[index]"
          :alt="'第 ' + (index + 1) + ' 张图片'"
          @load="imgLoading = false"
          @error="
            imgLoading = false;
            imgError = true
          "
        />
      </div>

      <button
        v-if="images.length > 1"
        class="lightbox__nav lightbox__nav--next"
        type="button"
        aria-label="下一张"
        @click.stop="go(1)"
      >
        <ChevronRight />
      </button>

      <div class="lightbox__counter">
        <span v-if="images.length > 1" aria-live="polite">{{ index + 1 }} / {{ images.length }}</span>
        <button aria-label="缩小图片" :disabled="scale <= 1 || imgError" @click="setScale(scale - .5)"><ZoomOut :size="18" /></button>
        <button aria-label="还原图片" @click="reset">{{ Math.round(scale * 100) }}%</button>
        <button aria-label="放大图片" :disabled="scale >= 4 || imgError" @click="setScale(scale + .5)"><ZoomIn :size="18" /></button>
      </div>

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
  overscroll-behavior: contain;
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

.lightbox__stage {
  display: flex;
  align-items: center;
  justify-content: center;
  width:100%;
  height:100%;
  overflow:hidden;
  touch-action:none;
  user-select:none;
}

.lightbox__image {
  max-width: 92vw;
  max-height:calc(100dvh - 8rem);
  border-radius: var(--radius-sm);
  object-fit: contain;
  cursor: zoom-in;
}

.lightbox__image.is-zoomed {
  cursor:grab;
}

.lightbox__image.is-hidden {
  opacity: 0;
  width: 0;
  height: 0;
}

.lightbox__status,
.lightbox__error {
  color: var(--color-text-muted);
  font-size: 0.875rem;
  text-align: center;
}

.lightbox__origin {
  color: var(--color-accent);
  text-decoration: underline;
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
  width:2.75rem;
  height:2.75rem;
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


  .lightbox__nav--prev {
    left: 0.4rem;
  }

  .lightbox__nav--next {
    right: 0.4rem;
  }
}
.lightbox__close,.lightbox__nav,.lightbox__counter { z-index:1; }
.lightbox__counter {
  display:flex; align-items:center; padding-inline:.45rem; background:var(--color-glass-nav-strong);
  border:1px solid var(--color-border); border-radius:var(--radius-pill); bottom:max(.8rem,env(safe-area-inset-bottom));
}
.lightbox__counter span { padding-inline:.6rem; }
.lightbox__counter button { min-width:44px; height:44px; color:var(--color-text); background:none; border:none; cursor:pointer; display:grid; place-items:center; }
.lightbox__counter button:enabled:hover { color:var(--color-accent); }
.lightbox__counter button:disabled { opacity:.4; cursor:default; }
@media(prefers-reduced-motion:no-preference) {
  .lightbox__image:not(.dragging) { transition:transform .18s var(--ease-out); }
  .lightbox__image:not(.is-hidden) { animation:lightbox-in .2s ease; }
}
</style>
