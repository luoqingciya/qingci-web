<script setup lang="ts">
/**
 * 自定义下拉选择器（替代原生 `<select>`）。
 *
 * **为什么不用原生**：原生 `<option>` 列表由操作系统绘制，深色主题下是刺眼的
 * 系统白底，且无法加图标/副标题/分组样式。这里自己画面板，风格与全站一致。
 *
 * 无障碍：用 `role="listbox"` + `role="option"` + `aria-selected`，
 * 键盘支持 ↑↓ 移动、Enter 选中、Esc 关闭、Home/End 跳首尾、Tab 关闭并交出焦点。
 *
 * 两点容易写错、写错了屏幕阅读器就不工作的细节：
 *
 * 1. `aria-activedescendant` 必须挂在**持有焦点的元素**上（这里的 `role="combobox"`
 *    按钮），不是挂在 `role="listbox"` 的 `<ul>` 上——挂在后者等于没挂；
 * 2. 选项 id 必须**全局唯一**。早先用 `${id}-opt-${index}`，调用方不传 `id` 时
 *    就成了 `undefined-opt-0`，同一页两个下拉就撞 id，`aria-activedescendant`
 *    指向谁全看浏览器心情。现在用 `useId()` 兜底。
 */
import { positionFloatingPanel } from '../utils/floatingPanel'
import { computed, nextTick, ref, useId, watch } from 'vue'

export interface SelectOption {
  value: string | number | null
  label: string
  /** 次要说明，显示在标签右侧 */
  hint?: string
  disabled?: boolean
}

const props = withDefaults(
  defineProps<{
    modelValue: string | number | null
    options: SelectOption[]
    placeholder?: string
    ariaLabel?: string
    disabled?: boolean
    id?: string
  }>(),
  { placeholder: '请选择', disabled: false },
)

const emit = defineEmits<{
  'update:modelValue': [value: SelectOption['value']]
  change: [value: SelectOption['value']]
}>()

/** 调用方没给 id 时自己生成一个（Vue 3.5 的 useId 保证同页唯一） */
const autoId = useId()
const triggerId = computed(() => props.id ?? `select-${autoId}`)

const open = ref(false)
const openUpward = ref(false)
const activeIndex = ref(-1)
const rootRef = ref<HTMLElement | null>(null)
const triggerRef = ref<HTMLButtonElement | null>(null)
const listRef = ref<HTMLElement | null>(null)

const selected = computed(() => props.options.find((o) => o.value === props.modelValue))

function positionList(): void {
  const root = rootRef.value
  const list = listRef.value
  if (!root || !list) return
  const rect = root.getBoundingClientRect()
  if (positionFloatingPanel(list, rect, Math.max(rect.width, 156), 260)) return
  const below = window.innerHeight - rect.bottom - 12
  openUpward.value = below < Math.min(list.scrollHeight, 240) && rect.top > below
}

function firstEnabledIndex(fromStart = true): number {
  const list = props.options
  if (!list.length) return -1
  if (fromStart) {
    return list.findIndex((o) => !o.disabled)
  }
  for (let i = list.length - 1; i >= 0; i--) {
    if (!list[i].disabled) return i
  }
  return -1
}

function toggle(): void {
  if (props.disabled) return
  open.value = !open.value
  if (open.value) {
    const idx = props.options.findIndex((o) => o.value === props.modelValue && !o.disabled)
    activeIndex.value = idx >= 0 ? idx : firstEnabledIndex(true)
    void nextTick(() => {
      positionList()
      scrollActiveIntoView()
    })
  }
}

function close(restoreFocus = false): void {
  open.value = false
  if (restoreFocus) triggerRef.value?.focus()
}

function choose(option: SelectOption): void {
  if (option.disabled) return
  emit('update:modelValue', option.value)
  if (option.value !== props.modelValue) emit('change', option.value)
  close(true)
}

function move(delta: number): void {
  const list = props.options
  if (!list.length) return
  let index = activeIndex.value
  if (index < 0) {
    index = delta > 0 ? 0 : list.length - 1
    if (!list[index].disabled) {
      activeIndex.value = index
      void nextTick(scrollActiveIntoView)
      return
    }
  }
  for (let step = 0; step < list.length; step++) {
    index = (index + delta + list.length) % list.length
    if (!list[index].disabled) {
      activeIndex.value = index
      void nextTick(scrollActiveIntoView)
      return
    }
  }
}

function scrollActiveIntoView(): void {
  const list = listRef.value
  if (!list || activeIndex.value < 0) return
  const el = list.children[activeIndex.value] as HTMLElement | undefined
  if (!el) return
  if (el.offsetTop < list.scrollTop) list.scrollTop = el.offsetTop
  else if (el.offsetTop + el.offsetHeight > list.scrollTop + list.clientHeight) {
    list.scrollTop = el.offsetTop + el.offsetHeight - list.clientHeight
  }
}

let prefix = ''
let lastKey = 0
function onKeydown(event: KeyboardEvent): void {
  if (props.disabled || event.isComposing) return
  if (event.key.length === 1 && event.key !== ' ' && !event.ctrlKey && !event.metaKey && !event.altKey) {
    event.preventDefault()
    const now = Date.now()
    const key = event.key.toLocaleLowerCase()
    prefix = open.value && now - lastKey < 800 ? prefix + key : key
    lastKey = now
    if (!open.value) toggle()
    const match = props.options.findIndex(o => !o.disabled && o.label.toLocaleLowerCase().includes(prefix))
    if (match >= 0) {
      activeIndex.value = match
      void nextTick(scrollActiveIntoView)
    }
    return
  }
  if (!open.value) {
    if (
      event.key === 'Enter' ||
      event.key === ' ' ||
      event.key === 'ArrowDown' ||
      event.key === 'ArrowUp'
    ) {
      event.preventDefault()
      toggle()
    }
    return
  }
  switch (event.key) {
    case 'ArrowDown':
      event.preventDefault()
      move(1)
      break
    case 'ArrowUp':
      event.preventDefault()
      move(-1)
      break
    case 'Home':
      event.preventDefault()
      activeIndex.value = firstEnabledIndex(true)
      void nextTick(scrollActiveIntoView)
      break
    case 'End':
      event.preventDefault()
      activeIndex.value = firstEnabledIndex(false)
      void nextTick(scrollActiveIntoView)
      break
    case 'Enter':
    case ' ':
      event.preventDefault()
      if (activeIndex.value >= 0 && props.options[activeIndex.value]) {
        choose(props.options[activeIndex.value])
      }
      break
    case 'Escape':
      event.stopPropagation()
      event.preventDefault()
      close(true)
      break
    case 'Tab':
      close(false)
      break
    default:
      break
  }
}

function outside(event: Event) {
  if (rootRef.value && !event.composedPath().includes(rootRef.value)) close()
}
function onScroll(event: Event) {
  if (event.target !== listRef.value) close()
}
watch(open, (value, _, cleanup) => {
  if (!value) return
  document.addEventListener('pointerdown', outside, true)
  document.addEventListener('focusin', outside)
  document.addEventListener('scroll', onScroll, true)
  window.addEventListener('resize', positionList)
  cleanup(() => {
    document.removeEventListener('pointerdown', outside, true)
    document.removeEventListener('focusin', outside)
    document.removeEventListener('scroll', onScroll, true)
    window.removeEventListener('resize', positionList)
  })
})
watch(() => props.disabled, value => { if (value) close() })
</script>

<template>
  <div ref="rootRef" class="select" :class="{ 'select--open': open, 'select--disabled': disabled }">
    <button
      :id="triggerId"
      ref="triggerRef"
      class="select__trigger"
      type="button"
      role="combobox"
      :aria-label="ariaLabel"
      aria-haspopup="listbox"
      :aria-expanded="open"
      :aria-controls="open ? `${triggerId}-list` : undefined"
      :aria-activedescendant="
        open && activeIndex >= 0 ? `${triggerId}-opt-${activeIndex}` : undefined
      "
      :disabled="disabled"
      @click="toggle"
      @keydown="onKeydown"
    >
      <span v-if="selected" class="select__value">{{ selected.label }}</span>
      <span v-else class="select__placeholder">{{ placeholder }}</span>
      <span class="select__caret" aria-hidden="true"></span>
    </button>

    <transition name="select-pop">
      <ul
        v-if="open"
        :id="`${triggerId}-list`"
        ref="listRef"
        class="select__list"
        :class="{ 'select__list--up': openUpward }"
        role="listbox"
        popover="manual"
        :aria-label="ariaLabel"
        @mousedown.prevent
      >
        <li v-if="!options.length" class="select__empty">暂无可选项</li>
        <li
          v-for="(option, index) in options"
          :id="`${triggerId}-opt-${index}`"
          :key="index"
          class="select__option"
          role="option"
          :aria-selected="option.value === modelValue"
          :aria-disabled="option.disabled || undefined"
          :class="{
            'is-active': index === activeIndex,
            'is-selected': option.value === modelValue,
            'is-disabled': option.disabled,
          }"
          @click.prevent="choose(option)"
          @mouseenter="!option.disabled && (activeIndex = index)"
        >
          <span class="select__option-label">{{ option.label }}</span>
          <span v-if="option.hint" class="select__option-hint">{{ option.hint }}</span>
          <span v-if="option.value === modelValue" class="select__check" aria-hidden="true">✓</span>
        </li>
      </ul>
    </transition>
  </div>
</template>

<style scoped>
.select {
  position: relative;
  min-width: 0;
}

.select__trigger {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  width: 100%;
  padding: 0.5rem 0.75rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-input);
  color: var(--color-text);
  font-family: inherit;
  font-size: 0.9375rem;
  text-align: left;
  cursor: pointer;
  transition:
    border-color 0.2s ease,
    background 0.2s ease,
    box-shadow 0.2s ease;
}

.select__value, .select__placeholder, .select__option-label { min-width:0; overflow-wrap:anywhere; }
.select__trigger:hover:not(:disabled) {
  border-color: var(--color-border-strong);
}

.select--open .select__trigger,
.select__trigger:focus-visible {
  outline: none;
  border-color: var(--color-accent-border);
  background: var(--color-surface);
  box-shadow:
    0 0 0 3px var(--color-accent-soft),
    var(--shadow-glow);
}

.select--disabled .select__trigger {
  opacity: 0.5;
  cursor: not-allowed;
}

.select__placeholder {
  color: var(--color-text-muted);
  opacity: 0.75;
}

.select__caret {
  width: 0.45rem;
  height: 0.45rem;
  border-right: 1.5px solid currentColor;
  border-bottom: 1.5px solid currentColor;
  transform: translateY(-2px) rotate(45deg);
  opacity: 0.6;
  transition: transform 0.2s ease;
  flex-shrink: 0;
}

.select--open .select__caret {
  transform: translateY(2px) rotate(-135deg);
}

.select__list {
  position: absolute;
  z-index: var(--z-dropdown, 40);
  top: calc(100% + 0.35rem);
  left: 0;
  right: 0;
  max-height: 15rem;
  margin: 0;
  padding: var(--space-1);
  list-style: none;
  overflow-y: auto;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-md);
  background: var(--color-surface-elevated);
  box-shadow: var(--shadow-popover);
}

.select__list:popover-open {
  position:fixed;
  right:auto;
  bottom:auto;
  color:var(--color-text);
  overscroll-behavior:contain;
}
.select__list--up {
  top: auto;
  bottom: calc(100% + 0.35rem);
}

.select__empty {
  padding: 0.55rem 0.75rem;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
  text-align: center;
}

.select__option {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  padding: 0.45rem 0.65rem;
  border-radius: var(--radius-sm);
  font-size: 0.875rem;
  cursor: pointer;
}

.select__option.is-active {
  background: var(--color-accent-soft);
}

.select__option.is-selected .select__option-label {
  color: var(--color-accent);
}

.select__option.is-disabled {
  opacity: 0.4;
  cursor: not-allowed;
}

.select__option-label {
  flex: 1;
}

.select__option-hint {
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.select__check {
  color: var(--color-accent);
  font-size: 0.8125rem;
}

.select-pop-enter-active,
.select-pop-leave-active {
  transition:
    opacity 0.14s ease,
    transform 0.14s ease;
}

.select-pop-enter-from,
.select-pop-leave-to {
  opacity: 0;
  transform: translateY(-4px);
}
@media (max-width:60rem) {
  .select__trigger, .select__option { min-height:44px; }
}
</style>
