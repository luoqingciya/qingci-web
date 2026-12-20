<script setup lang="ts">
/**
 * AI 文本助手（规划书 10.3）：对一段文本做「摘要」或「改写」，结果先展示再决定是否应用。
 *
 * 三个刻意的设计：
 *
 * - **AI 未启用时整个组件不渲染**。判断放在组件内部而不是靠调用方加 `v-if`——
 *   调用方总会忘，而「点了才发现不能用」是最差的交互。
 * - **结果先看后应用**。AI 输出不可控，直接覆盖用户正文是不可接受的；
 *   应用动作由父组件决定（替换 / 追加 / 填入某个字段）。
 * - **处理哪段文本由父组件决定**（选中内容优先、没有选中则整篇），
 *   因为只有父组件知道编辑器里有没有选区。
 */
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'

import { useToast } from '../composables/useToast'
import { describeAIError, isAbortError, useAI } from '../composables/useAI'

const props = defineProps<{
  /** 待处理文本；空串表示没有可处理的内容 */
  text: string
  /** 全文、文档和选区任一变化，旧结果都不能再应用。 */
  documentText: string
  target: string
  summary?: string
  /** 无内容时的提示文案 */
  emptyHint?: string
  /** 两个动作的应用按钮文案，由父组件决定「应用到哪」 */
  applyLabels: { summary: string; rewrite: string }
}>()

const emit = defineEmits<{
  apply: [payload: { text: string; mode: 'summary' | 'rewrite' }]
}>()

const { enabled, statusFailed, ensureStatus, summarize } = useAI()

const busy = ref<'summary' | 'rewrite' | null>(null)
const result = ref<{ text: string; mode: 'summary' | 'rewrite' } | null>(null)
const error = ref<string | null>(null)
let controller: AbortController | null = null

const canRun = computed(() => props.text.trim().length > 0)

function cancel(): void {
  controller?.abort()
  controller = null
  busy.value = null
}

watch(
  () => [props.documentText, props.target, props.text, props.summary],
  () => {
    if (!busy.value && !result.value) return
    cancel()
    result.value = null
    error.value = '原文或选区已变化，请重新生成。'
  },
)

async function run(mode: 'summary' | 'rewrite'): Promise<void> {
  if (!canRun.value || busy.value) return
  controller?.abort()
  const active = new AbortController()
  controller = active
  result.value = null
  busy.value = mode
  error.value = null
  try {
    const output = await summarize(props.text, mode, active.signal)
    if (controller === active) result.value = { text: output, mode }
  } catch (err) {
    if (active.signal.aborted || isAbortError(err)) return
    error.value = describeAIError(err)
    result.value = null
  } finally {
    if (controller === active) {
      controller = null
      busy.value = null
    }
  }
}

async function copyResult() {
  if (!result.value) return
  try {
    await navigator.clipboard.writeText(result.value.text)
    useToast().success('已复制 AI 结果')
  } catch {
    useToast().error('无法访问剪贴板，请手动复制')
  }
}

function apply(): void {
  if (!result.value) return
  emit('apply', result.value)
  result.value = null
}

onMounted(() => {
  void ensureStatus()
})

onBeforeUnmount(cancel)
</script>

<template>
  <button v-if="statusFailed" class="button button--sm" type="button" @click="ensureStatus">AI 状态获取失败，重试</button>
  <div v-if="enabled" class="ai">
    <div class="ai__bar">
      <span class="ai__label">AI 助手</span>
      <button
        class="link"
        type="button"
        :disabled="!canRun || busy !== null"
        @click="run('summary')"
      >
        {{ busy === 'summary' ? '生成中…' : '摘要' }}
      </button>
      <button
        class="link"
        type="button"
        :disabled="!canRun || busy !== null"
        @click="run('rewrite')"
      >
        {{ busy === 'rewrite' ? '改写中…' : '改写' }}
      </button>
      <button
        v-if="busy !== null"
        class="link link--danger"
        type="button"
        @click="cancel"
      >
        取消
      </button>
      <span v-if="!canRun && emptyHint" class="ai__hint">{{ emptyHint }}</span>
      <span v-else-if="canRun" class="ai__hint">将处理 {{ text.trim().length }} 字</span>
    </div>

    <p v-if="error" role="status" class="ai__error">{{ error }}</p>

    <div v-if="result" class="ai__result">
      <details><summary>对照原文</summary><p class="ai__result-text">{{ props.text }}</p></details>
      <p class="ai__result-head">
        {{ result.mode === 'summary' ? '摘要结果' : '改写结果' }}
      </p>
      <p class="ai__result-text">{{ result.text }}</p>
      <div class="ai__result-actions">
        <button class="button button--primary" type="button" @click="apply">
          {{ props.applyLabels[result.mode] }}
        </button>
        <button class="button" type="button" @click="copyResult">复制结果</button>
        <button class="button" type="button" @click="result = null">丢弃</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.ai {
  margin: 0.7rem 0;
  padding: 0.6rem 0.75rem;
  border: 1px solid var(--color-accent-soft);
  border-radius: var(--radius);
}

.ai__bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.8rem;
  font-size: 0.8125rem;
}

.ai__label {
  font-size: 0.75rem;
  color: var(--color-accent);
}

.ai__hint {
  font-size: 0.6875rem;
  color: var(--color-text-muted);
}

.ai__error {
  margin: 0.5rem 0 0;
  font-size: 0.75rem;
  color: var(--color-danger);
}

.ai__result {
  margin-top: 0.6rem;
  padding: 0.6rem 0.7rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-surface-soft);
}

.ai__result-head {
  margin: 0 0 0.35rem;
  font-size: 0.6875rem;
  color: var(--color-text-muted);
}

.ai__result-text {
  margin: 0;
  font-size: 0.8125rem;
  line-height: 1.8;
  white-space: pre-wrap;
  word-break: break-word;
}

.ai__result-actions {
  display: flex;
  gap: 0.5rem;
  margin-top: 0.7rem;
}

.button {
  padding: 0.35rem 0.85rem;
  font-size: 0.75rem;
}
</style>
