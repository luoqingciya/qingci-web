<script setup lang="ts">
/**
 * 交互组件演练页（**仅开发环境**，见 router 的 devRoutes）。
 *
 * 用途：把 `SelectField` / `DateTimeField` / `FileUploader` / `useDialog`
 * 放在一起真实渲染与点击，供 `_smoke/probe_interactions.mjs` 用 CDP 验证行为。
 * 生产构建不会包含它（路由只在 `import.meta.env.DEV` 下注册）。
 */
import { ref } from 'vue'

import DateTimeField from '../../components/DateTimeField.vue'
import FileUploader from '../../components/FileUploader.vue'
import SelectField from '../../components/SelectField.vue'
import { useDialog } from '../../composables/useDialog'

const dialog = useDialog()

const priority = ref<number>(0)
const due = ref('')
const picked = ref<string[]>([])

const PRIORITIES = [
  { value: 0, label: '优先级：无' },
  { value: 1, label: '优先级：低' },
  { value: 2, label: '优先级：中' },
  { value: 3, label: '优先级：高' },
]

declare global {
  interface Window {
    __lastConfirmResult?: boolean
    __lastPromptResult?: string | null
  }
}

async function runConfirm(): Promise<void> {
  const ok = await dialog.confirm({
    title: '删除这条笔记？',
    message: '该操作不可撤销。',
    tone: 'danger',
    confirmText: '删除',
  })
  window.__lastConfirmResult = ok
}

async function runPrompt(): Promise<void> {
  const name = await dialog.promptOne({
    title: '新建分类',
    label: '分类名称',
    placeholder: '例如：前端笔记',
    confirmText: '创建',
  })
  window.__lastPromptResult = name
}

function onFiles(files: File[]): void {
  picked.value = files.map((f) => f.name)
}
</script>

<template>
  <div style="padding: 3rem; max-width: 42rem; margin: 0 auto">
    <h1 style="margin-bottom: 1.5rem">交互组件演练</h1>

    <div style="display: flex; flex-direction: column; gap: 1.25rem">
      <SelectField v-model="priority" :options="PRIORITIES" />
      <DateTimeField v-model="due" />
      <FileUploader @select="onFiles" />
      <FileUploader compact label="插入图片" @select="onFiles" />

      <div style="display: flex; gap: 0.75rem">
        <button id="btn-confirm" class="button" type="button" @click="runConfirm">
          触发 confirm
        </button>
        <button id="btn-prompt" class="button button--primary" type="button" @click="runPrompt">
          触发 prompt
        </button>
      </div>

      <p v-if="picked.length" style="font-size: 0.8125rem">已选：{{ picked.join('、') }}</p>
    </div>
  </div>
</template>
