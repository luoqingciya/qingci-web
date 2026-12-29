<script setup lang="ts">
import { ref, watch } from 'vue'
import { Minus, Plus, RotateCcw, Share2, Type } from '@lucide/vue'
import { preview, sharing } from '../composables/usePageMeta'

const emit = defineEmits<{ change: [style: Record<string,string>] }>()
const open = ref(false)
const trigger = ref<HTMLButtonElement>()
const key = 'qingci:reading:v1'
const defaults = { size:100, airy:false, serif:false }
function read() {
  try {
    const value = JSON.parse(localStorage.getItem(key) || 'null')
    if (Number.isInteger(value?.size) && value.size >= 90 && value.size <= 140) {
      return { size:Number(value.size), airy:value.airy === true, serif:value.serif === true }
    }
  } catch { /* 不可访问本地存储时保留本次会话的设置 */ }
  return { ...defaults }
}
const prefs = ref(read())
watch(prefs, p => {
  emit('change', {
    '--read-size':p.size / 100 + 'rem',
    '--read-leading':p.airy ? '2.15' : '1.85',
    '--read-family':p.serif ? '"Songti SC","Noto Serif CJK SC",SimSun,serif' : 'var(--font-sans)',
  })
}, { immediate:true, deep:true })
watch(prefs, p => {
  try { localStorage.setItem(key, JSON.stringify(p)) } catch { /* 仅当前文章 */ }
}, {deep:true})
function close() {
  if (!open.value) return
  open.value = false
  trigger.value?.focus()
}
</script>
<template>
  <div class="reader" @keydown.esc="close">
    <div class="tools">
      <button type="button" ref="trigger" :aria-expanded="open" aria-controls="reading-tools" @click="open = !open">
        <Type :size="16" /> 阅读设置
      </button>
      <button v-if="preview" type="button" aria-haspopup="dialog" @click="sharing = true"><Share2 :size="15" /> 分享文章</button>
    </div>
    <div v-show="open" id="reading-tools" class="tools options">
      <div class="step">
        <button aria-label="缩小字号" :disabled="prefs.size <= 90" @click="prefs.size -= 5"><Minus :size="16" /></button>
        <output>{{ prefs.size }}%</output>
        <button aria-label="增大字号" :disabled="prefs.size >= 140" @click="prefs.size += 5"><Plus :size="16" /></button>
      </div>
      <button :aria-pressed="prefs.serif" @click="prefs.serif = !prefs.serif">衬线字体</button>
      <button :aria-pressed="prefs.airy" @click="prefs.airy = !prefs.airy">宽松行距</button>
      <button @click="prefs = { ...defaults }"><RotateCcw :size="14" /> 重置</button>
    </div>
  </div>
</template>
<style scoped>
.reader { margin-top:.8rem; font-size:var(--text-sm); }
.tools,.step,button { display:flex; align-items:center; gap:.45rem; }
.tools { flex-wrap:wrap; }
button { font:inherit; padding:.5rem .8rem; border:1px solid var(--color-border-soft); color:var(--color-text-secondary);
  border-radius:var(--radius-sm); background:var(--color-input); cursor:pointer; min-height:2.55rem; }
button:is([aria-pressed=true],[aria-expanded=true],:enabled:hover) { background:var(--color-accent-soft); color:var(--color-accent); }
button:disabled { opacity:.45; cursor:default; }
.options { padding-top:.7rem; }
.step output { text-align:center; min-width:3.1rem; font-variant-numeric:tabular-nums; }
@media(max-width:48rem){ button { min-height:44px; min-width:44px; } }
@media(prefers-reduced-motion:no-preference){ .options { animation:reader-enter .22s var(--ease-out); } }
</style>
