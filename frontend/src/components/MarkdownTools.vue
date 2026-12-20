<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue'
import { useDialog } from '../composables/useDialog'

const text = defineModel<string>({ required: true })
const props = defineProps<{
  input: HTMLTextAreaElement | null
  hideCount?: boolean
  preview?: HTMLElement | null
}>()
const dialog = useDialog()
const versions = ref<{ body: string; label: string }[]>([])
const count = computed(() => Array.from(text.value.replace(/\s/g, '')).length)
const tools = [
  ['标题', '## ', '', '小标题'],
  ['粗体', '**', '**', '加粗文字'],
  ['引用', '> ', '', '引用内容'],
  ['列表', '- ', '', '列表项'],
  ['代码', '`', '`', '代码'],
  ['链接', '[', '](https://)', '链接文字'],
]

// 按编辑停顿合并连续输入。只在本次编辑期间保留，避免把私人正文长期写入浏览器。
let lastChange = 0
function checkpoint(label: string, body = text.value) {
  if (!body || versions.value[0]?.body === body) return
  versions.value.unshift({ body, label: label + ' ' + new Date().toLocaleTimeString() })
  versions.value.length = Math.min(8, versions.value.length)
}
defineExpose({ checkpoint })

watch(text, (_, previous) => {
  const now = Date.now()
  if (now - lastChange > 2500) checkpoint('编辑前', previous)
  lastChange = now
})

async function restore(event: Event) {
  const select = event.target as HTMLSelectElement
  const version = versions.value[Number(select.value)]
  select.value = ''
  const input = props.input
  if (!version || !input || version.body === text.value) return
  const confirmed = await dialog.confirm({
    title: '恢复此版本的正文？',
    message: version.body.slice(0, 160) + (version.body.length > 160 ? '…' : ''),
    confirmText: '恢复正文',
  })
  if (!confirmed || !input.isConnected) return
  checkpoint('恢复前')
  lastChange = Date.now()
  text.value = version.body
  input.focus()
}

async function format([, before, after, hint]: string[]) {
  const input = props.input
  if (!input) return
  const { selectionStart: start, selectionEnd: end } = input
  const body = text.value
  const selected = body.slice(start, end) || hint
  const prefix = !after && start && body[start - 1] !== '\n' ? '\n' + before : before
  checkpoint('排版前')
  text.value = body.slice(0, start) + prefix + selected + after + body.slice(end)
  await nextTick()
  input.focus()
  input.setSelectionRange(start + prefix.length, start + prefix.length + selected.length)
}

watch(() => [props.input, props.preview] as const, ([input, preview], _, cleanup) => {
  if (!input || !preview) return
  function sync() {
    if (!input || !preview) return
    const ratio = input.scrollTop / Math.max(1, input.scrollHeight - input.clientHeight)
    preview.scrollTop = ratio * (preview.scrollHeight - preview.clientHeight)
  }
  const observer = new MutationObserver(sync)
  observer.observe(preview, { childList: true, subtree: true })
  input.addEventListener('scroll', sync)
  sync()
  cleanup(() => {
    input.removeEventListener('scroll', sync)
    observer.disconnect()
  })
}, { flush: 'post' })
</script>

<template>
  <div v-show="input" class="md-tools" role="group" aria-label="Markdown 排版">
    <button v-for="tool in tools" :key="tool[0]" type="button" class="link"
      @mousedown.prevent @click="format(tool)">{{ tool[0] }}</button>
    <select v-if="versions.length" aria-label="恢复本次编辑的正文" @change="restore">
      <option disabled value="" selected>本次历史</option>
      <option v-for="(version, i) in versions" :key="i" :value="i">
        {{ version.label }} · {{ version.body.slice(0, 20) }}
      </option>
    </select>
    <span v-if="!hideCount">{{ count }} 字</span>
  </div>
</template>

<style scoped>
.md-tools { display: flex; align-items: center; gap: .45rem .8rem; flex-wrap: wrap; font-size: .8125rem; padding: .5rem .75rem; border-block: 1px solid var(--color-border-soft); }
.md-tools span { margin-left: auto; color: var(--color-text-muted); }
.md-tools select { width: 6.6rem; color: inherit; background: var(--color-input); border: 1px solid var(--color-border); border-radius: var(--radius-sm); padding: .2rem; }
</style>
