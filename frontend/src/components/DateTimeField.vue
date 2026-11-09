<script setup lang="ts">
/**
 * 日期时间选择器（替代原生 `<input type="datetime-local">`）。
 *
 * **为什么自建**：原生 datetime-local 的日历弹层由浏览器绘制，深色主题下
 * 是一块系统白底，各浏览器长相还不一样；且不支持「今天/明天/清除」这类常用快捷。
 *
 * 对外值格式：`YYYY-MM-DDTHH:mm`（**本地时间、无时区**），
 * 与原生 `datetime-local` 的 `value` 完全一致，因此调用方无需改解析逻辑。
 */
import { computed, onMounted, onUnmounted, ref } from 'vue'

const props = withDefaults(
  defineProps<{
    modelValue: string
    placeholder?: string
    disabled?: boolean
    id?: string
  }>(),
  { placeholder: '选择日期与时间' },
)

const emit = defineEmits<{ 'update:modelValue': [value: string] }>()

const open = ref(false)
const rootRef = ref<HTMLElement | null>(null)

/** 视图所在月份（只看年月，日由 modelValue 决定） */
const viewYear = ref(new Date().getFullYear())
const viewMonth = ref(new Date().getMonth())

const WEEKDAYS = ['一', '二', '三', '四', '五', '六', '日']

function pad(n: number): string {
  return String(n).padStart(2, '0')
}

function toValue(date: Date, hour: number, minute: number): string {
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(hour)}:${pad(minute)}`
}

const parsed = computed(() => {
  if (!props.modelValue) return null
  const [datePart, timePart] = props.modelValue.split('T')
  if (!datePart) return null
  const [y, m, d] = datePart.split('-').map(Number)
  const [h, min] = (timePart ?? '00:00').split(':').map(Number)
  if (!y || !m || !d) return null
  return { y, m, d, h: h || 0, min: min || 0 }
})

const displayText = computed(() => {
  const p = parsed.value
  if (!p) return ''
  const week = WEEKDAYS[(new Date(p.y, p.m - 1, p.d).getDay() + 6) % 7]
  return `${p.y}年${p.m}月${p.d}日 周${week} ${pad(p.h)}:${pad(p.min)}`
})

const hour = ref(9)
const minute = ref(0)

/** 打开时把视图定位到已选月份（或今天），并同步时间。 */
function syncFromValue(): void {
  const p = parsed.value
  const now = new Date()
  if (p) {
    viewYear.value = p.y
    viewMonth.value = p.m - 1
    hour.value = p.h
    minute.value = p.min
  } else {
    viewYear.value = now.getFullYear()
    viewMonth.value = now.getMonth()
    hour.value = 9
    minute.value = 0
  }
}

function toggle(): void {
  if (props.disabled) return
  open.value = !open.value
  if (open.value) syncFromValue()
}

/** 当月网格：周一为一周之首，前置补空格。 */
const grid = computed(() => {
  const first = new Date(viewYear.value, viewMonth.value, 1)
  const daysInMonth = new Date(viewYear.value, viewMonth.value + 1, 0).getDate()
  const leading = (first.getDay() + 6) % 7
  const cells: Array<{ day: number; date: Date } | null> = []
  for (let i = 0; i < leading; i++) cells.push(null)
  for (let day = 1; day <= daysInMonth; day++) {
    cells.push({ day, date: new Date(viewYear.value, viewMonth.value, day) })
  }
  return cells
})

const monthLabel = computed(() => `${viewYear.value} 年 ${viewMonth.value + 1} 月`)

function shiftMonth(delta: number): void {
  const next = new Date(viewYear.value, viewMonth.value + delta, 1)
  viewYear.value = next.getFullYear()
  viewMonth.value = next.getMonth()
}

function isSelected(date: Date): boolean {
  const p = parsed.value
  return !!p && date.getFullYear() === p.y && date.getMonth() === p.m - 1 && date.getDate() === p.d
}

function isToday(date: Date): boolean {
  const now = new Date()
  return (
    date.getFullYear() === now.getFullYear() &&
    date.getMonth() === now.getMonth() &&
    date.getDate() === now.getDate()
  )
}

function pickDay(date: Date): void {
  emit('update:modelValue', toValue(date, hour.value, minute.value))
  open.value = false
}

function quickPick(offsetDays: number): void {
  const target = new Date()
  target.setDate(target.getDate() + offsetDays)
  emit('update:modelValue', toValue(target, hour.value, minute.value))
  open.value = false
}

function onTimeChange(): void {
  const p = parsed.value
  if (!p) return
  emit(
    'update:modelValue',
    toValue(new Date(p.y, p.m - 1, p.d), Number(hour.value), Number(minute.value)),
  )
}

function clear(): void {
  emit('update:modelValue', '')
  open.value = false
}

function onDocumentClick(event: MouseEvent): void {
  if (!open.value) return
  if (rootRef.value && !rootRef.value.contains(event.target as Node)) open.value = false
}

onMounted(() => document.addEventListener('click', onDocumentClick))
onUnmounted(() => document.removeEventListener('click', onDocumentClick))
</script>

<template>
  <div ref="rootRef" class="dt">
    <button
      :id="id"
      class="dt__trigger"
      type="button"
      :disabled="disabled"
      :aria-expanded="open"
      @click="toggle"
    >
      <span v-if="displayText" class="dt__value">{{ displayText }}</span>
      <span v-else class="dt__placeholder">{{ placeholder }}</span>
      <span class="dt__calendar-icon" aria-hidden="true">▤</span>
    </button>

    <transition name="dt-pop">
      <div v-if="open" class="dt__panel" role="dialog" aria-label="选择日期与时间">
        <div class="dt__head">
          <button class="dt__nav" type="button" aria-label="上个月" @click="shiftMonth(-1)">‹</button>
          <span class="dt__month">{{ monthLabel }}</span>
          <button class="dt__nav" type="button" aria-label="下个月" @click="shiftMonth(1)">›</button>
        </div>

        <div class="dt__weekdays">
          <span v-for="w in WEEKDAYS" :key="w" class="dt__weekday">{{ w }}</span>
        </div>

        <div class="dt__grid">
          <template v-for="(cell, i) in grid" :key="i">
            <span v-if="!cell" class="dt__empty" />
            <button
              v-else
              class="dt__day"
              type="button"
              :class="{ 'is-selected': isSelected(cell.date), 'is-today': isToday(cell.date) }"
              @click="pickDay(cell.date)"
            >
              {{ cell.day }}
            </button>
          </template>
        </div>

        <div class="dt__time">
          <label class="dt__time-field">
            <span>时</span>
            <input
              v-model.number="hour"
              class="field__input dt__time-input"
              type="number"
              min="0"
              max="23"
              @change="onTimeChange"
            />
          </label>
          <label class="dt__time-field">
            <span>分</span>
            <input
              v-model.number="minute"
              class="field__input dt__time-input"
              type="number"
              min="0"
              max="59"
              @change="onTimeChange"
            />
          </label>
        </div>

        <div class="dt__quick">
          <button class="dt__quick-btn" type="button" @click="quickPick(0)">今天</button>
          <button class="dt__quick-btn" type="button" @click="quickPick(1)">明天</button>
          <button class="dt__quick-btn" type="button" @click="quickPick(7)">一周后</button>
          <button class="dt__quick-btn dt__quick-btn--muted" type="button" @click="clear">
            清除
          </button>
        </div>
      </div>
    </transition>
  </div>
</template>

<style scoped>
.dt {
  position: relative;
}

.dt__trigger {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  width: 100%;
  padding: 0.5rem 0.75rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-surface-soft);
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

.dt__trigger:hover:not(:disabled) {
  border-color: var(--color-border-strong);
}

.dt__trigger:focus-visible {
  outline: none;
  border-color: var(--color-accent-border);
  background: var(--color-surface);
  box-shadow:
    0 0 0 3px var(--color-accent-soft),
    var(--shadow-glow);
}

.dt__placeholder {
  color: var(--color-text-muted);
  opacity: 0.75;
}

.dt__calendar-icon {
  opacity: 0.55;
  font-size: 0.875rem;
  flex-shrink: 0;
}

.dt__panel {
  position: absolute;
  z-index: 30;
  top: calc(100% + 0.35rem);
  left: 0;
  width: 17.5rem;
  padding: 0.75rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-glass-nav-strong, var(--color-bg));
  backdrop-filter: blur(var(--glass-blur, 14px)) saturate(var(--glass-saturate, 1.4));
  box-shadow: 0 16px 40px rgba(0, 0, 0, 0.5);
}

.dt__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 0.5rem;
}

.dt__month {
  font-size: 0.8125rem;
  font-weight: 600;
}

.dt__nav {
  width: 1.75rem;
  height: 1.75rem;
  border: none;
  border-radius: 50%;
  background: transparent;
  color: var(--color-text-muted);
  font-size: 1.1rem;
  line-height: 1;
  cursor: pointer;
}

.dt__nav:hover {
  background: var(--color-sheen);
  color: var(--color-text);
}

.dt__weekdays,
.dt__grid {
  display: grid;
  grid-template-columns: repeat(7, 1fr);
  gap: 2px;
}

.dt__weekday {
  padding: 0.2rem 0;
  font-size: 0.6875rem;
  color: var(--color-text-muted);
  text-align: center;
}

.dt__day,
.dt__empty {
  aspect-ratio: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: 0.45rem;
  background: transparent;
  color: var(--color-text);
  font-family: inherit;
  font-size: 0.8125rem;
  cursor: pointer;
}

.dt__day:hover {
  background: var(--color-sheen);
}

.dt__day.is-today {
  color: var(--color-accent);
  font-weight: 600;
}

.dt__day.is-selected {
  background: var(--color-accent);
  /* 与主按钮的深字同源（#2a2418）：金色底上必须用深暖棕，白字对比度不足 */
  color: #2a2418;
  font-weight: 600;
}

.dt__time {
  display: flex;
  gap: 0.5rem;
  margin-top: 0.6rem;
  padding-top: 0.6rem;
  border-top: 1px solid var(--color-border-soft);
}

.dt__time-field {
  display: flex;
  align-items: center;
  gap: 0.35rem;
  flex: 1;
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.dt__time-input {
  width: 100%;
  padding: 0.3rem 0.45rem;
  font-size: 0.8125rem;
}

.dt__quick {
  display: flex;
  flex-wrap: wrap;
  gap: 0.35rem;
  margin-top: 0.6rem;
}

.dt__quick-btn {
  padding: 0.25rem 0.6rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-pill);
  background: var(--color-surface-soft);
  color: var(--color-text-muted);
  font-family: inherit;
  font-size: 0.6875rem;
  cursor: pointer;
  transition:
    color 0.15s ease,
    border-color 0.15s ease;
}

.dt__quick-btn:hover {
  color: var(--color-accent);
  border-color: var(--color-accent-border);
}

.dt__quick-btn--muted:hover {
  color: var(--color-danger);
  border-color: var(--color-danger-soft);
}

.dt-pop-enter-active,
.dt-pop-leave-active {
  transition:
    opacity 0.14s ease,
    transform 0.14s ease;
}

.dt-pop-enter-from,
.dt-pop-leave-to {
  opacity: 0;
  transform: translateY(-4px);
}
</style>
