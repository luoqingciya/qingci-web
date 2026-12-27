<script setup lang="ts">
import { ref } from 'vue'
import { Check, Copy, Eye, EyeOff } from '@lucide/vue'

const props = defineProps<{ title: string; text: string; secret?: boolean }>()
const visible = ref(!props.secret)
const copied = ref(false)
const failed = ref(false)

async function copy() {
  try {
    await navigator.clipboard.writeText(props.text)
    copied.value = true
    failed.value = false
  } catch {
    copied.value = false
    failed.value = true
  }
}
</script>

<template>
  <div>
    <div class="caption">
      <span>{{ title }}</span>
      <button v-if="secret" type="button" class="link" :aria-pressed="visible" @click="visible = !visible">
        <component :is="visible ? EyeOff : Eye" :size="15" />{{ visible ? '隐藏' : '显示' }}
      </button>
      <button type="button" class="link" :aria-label="'复制' + title" @click="copy">
        <component :is="copied ? Check : Copy" :size="15" /><span aria-live="polite">{{ copied ? '已复制' : '复制' }}</span>
      </button>
    </div>
    <pre :class="{ secret }" tabindex="0"><code>{{ visible ? text : '••••••••••••••••' }}</code></pre>
    <p v-if="failed" class="hint hint--error" role="alert">无法写入剪贴板，请{{ visible ? '' : '显示后' }}手动复制。</p>
  </div>
</template>

<style scoped>
.caption { display:flex; align-items:center; gap:.65rem; flex-wrap:wrap; font-size:var(--text-sm); }
.caption > span { margin-right:auto; }
.link { gap:.25rem; }
pre { font:var(--text-xs)/1.75 var(--font-mono); background:var(--color-input); border:1px solid var(--color-border);
  margin:.35rem 0 0; border-radius:var(--radius-sm); padding:.75rem; max-height:14rem; overflow:auto; white-space:pre-wrap; overflow-wrap:anywhere; }
.secret { border-color:var(--color-accent-border); user-select:all; }
</style>
