<script setup lang="ts">
import { Upload } from '@lucide/vue'
/**
 * 文件选择 / 拖拽上传（替代裸 `<input type="file">`）。
 *
 * **为什么自建**：原生 file input 的「选择文件」按钮由浏览器绘制（深色主题下是
 * 一块刺眼系统控件），且不支持拖拽。这里做成整块可点的虚线区域 + 拖拽高亮，
 * 视觉与站点一致，并显示文件名与体积。
 *
 * 只管**选文件**，不负责上传——上传逻辑（进度、错误、场景）留在调用方，
 * 因为各场景差别很大（有的即时上传，有的只是暂存待保存）。
 */
import { computed, ref } from 'vue'

import { useToast } from '../composables/useToast'
import { formatFileSize, matchesAccept } from '../utils/file'

const props = withDefaults(
  defineProps<{
    accept?: string
    multiple?: boolean
    disabled?: boolean
    /** 主文案 */
    label?: string
    /** 副文案（格式/大小限制提示） */
    hint?: string
    /** 紧凑模式（用于表单里的小型选择） */
    compact?: boolean
    /**
     * 体积上限（字节）。`<input accept>` 只约束系统文件选择器，
     * **拖拽完全不经过它**——不在这里校验，用户会拖进一个 50MB 的图，
     * 等上传接口报错才知道不行。
     */
    maxSize?: number
  }>(),
  { label: '点击选择文件，或拖拽到此处', disabled: false, compact: false },
)

const emit = defineEmits<{ select: [files: File[]]; reject: [message: string] }>()
const toast = useToast()

const inputRef = ref<HTMLInputElement | null>(null)
const dragging = ref(false)
const pickedNames = ref<string[]>([])

function openPicker(): void {
  if (props.disabled) return
  inputRef.value?.click()
}

function emitFiles(files: FileList | null): void {
  if (!files?.length) return
  const accepted: File[] = []
  const problems: string[] = []

  for (const file of Array.from(files)) {
    if (!matchesAccept(file, props.accept)) {
      problems.push(`${file.name}：格式不支持`)
      continue
    }
    if (props.maxSize && file.size > props.maxSize) {
      problems.push(`${file.name}：超过 ${formatFileSize(props.maxSize)}`)
      continue
    }
    accepted.push(file)
  }

  if (problems.length) {
    const message = problems.join('；')
    emit('reject', message)
    toast.error(message)
  }
  if (!accepted.length) return

  // 非多选场景只收第一个：拖进来一叠文件时，静默只传第一个比
  // 「传上去一堆再被调用方截断」要清楚
  const selected = props.multiple ? accepted : accepted.slice(0, 1)
  if (!props.multiple && accepted.length > 1) {
    toast.error('这里一次只能选一个文件，已取第一个')
  }

  pickedNames.value = selected.map((file) => file.name)
  emit('select', selected)
}

function onChange(event: Event): void {
  const input = event.target as HTMLInputElement
  emitFiles(input.files)
  // 允许连续选同一个文件两次
  input.value = ''
}

function onDrop(event: DragEvent): void {
  dragging.value = false
  if (props.disabled) return
  emitFiles(event.dataTransfer?.files ?? null)
}

function onDragOver(event: DragEvent): void {
  if (props.disabled) return
  event.preventDefault()
  dragging.value = true
}

function onDragLeave(): void {
  dragging.value = false
}

const summary = computed(() => {
  if (!pickedNames.value.length) return null
  if (pickedNames.value.length === 1) return pickedNames.value[0]
  return `已选择 ${pickedNames.value.length} 个文件`
})
</script>

<template>
  <div
    class="uploader"
    :class="{ 'uploader--dragging': dragging, 'uploader--disabled': disabled, 'uploader--compact': compact }"
    role="button"
    :tabindex="disabled ? -1 : 0"
    :aria-disabled="disabled"
    @click="openPicker"
    @keydown.enter.prevent="openPicker"
    @keydown.space.prevent="openPicker"
    @dragover="onDragOver"
    @dragleave="onDragLeave"
    @drop.prevent="onDrop"
  >
    <span class="uploader__icon" aria-hidden="true"><Upload :size="16" /></span>
    <span class="uploader__body">
      <span class="uploader__label">{{ dragging ? '松开即可选择' : label }}</span>
      <span v-if="hint" class="uploader__hint">{{ hint }}</span>
      <span v-if="summary" class="uploader__picked">{{ summary }}</span>
    </span>
    <input
      ref="inputRef"
      class="uploader__input"
      @click.stop
      type="file"
      :accept="accept"
      :multiple="multiple"
      :disabled="disabled"
      @change="onChange"
    />
  </div>
</template>

<style scoped>
.uploader {
  display: flex;
  align-items: center;
  gap: 0.75rem;
  padding: 1rem;
  border: 1px dashed var(--color-border-strong);
  border-radius: var(--radius-sm);
  background: var(--color-surface-soft);
  cursor: pointer;
  transition:
    border-color 0.2s ease,
    background 0.2s ease,
    box-shadow 0.2s ease;
}

.uploader:hover:not(.uploader--disabled) {
  border-color: var(--color-accent-border);
  background: var(--color-surface);
}

.uploader:focus-visible {
  outline: none;
  border-color: var(--color-accent-border);
  box-shadow:
    0 0 0 3px var(--color-accent-soft),
    var(--shadow-glow);
}

.uploader--dragging {
  border-color: var(--color-accent);
  border-style: solid;
  background: var(--color-accent-soft);
  box-shadow: var(--shadow-glow);
}

.uploader--disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.uploader--compact {
  padding: 0.6rem 0.8rem;
}

.uploader__icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 2rem;
  height: 2rem;
  border-radius: 50%;
  background: var(--color-sheen);
  color: var(--color-accent);
  font-size: 1rem;
  flex-shrink: 0;
}

.uploader--compact .uploader__icon {
  width: 1.5rem;
  height: 1.5rem;
  font-size: 0.8125rem;
}

.uploader__body {
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
  min-width: 0;
}

.uploader__label {
  font-size: 0.8125rem;
}

.uploader__hint {
  font-size: var(--text-xs);
  color: var(--color-text-muted);
}

.uploader__picked {
  font-size: 0.75rem;
  color: var(--color-accent);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.uploader__input {
  display: none;
}
</style>
