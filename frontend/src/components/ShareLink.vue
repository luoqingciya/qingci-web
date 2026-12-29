<script setup lang="ts">
import { ref, watch } from 'vue'
import { ArrowUpRight, Check, Copy } from '@lucide/vue'
import { useCopyLink } from '../composables/useCopyLink'

const props = withDefaults(defineProps<{
  url: string
  label: string
  display?: string
  variant?: 'compact' | 'actions' | 'full'
  inactive?: boolean
  disabled?: boolean
}>(), { variant: 'compact' })

const { state, copy, reset } = useCopyLink(() => props.url)
const dialog = ref<HTMLDialogElement>()
const field = ref<HTMLTextAreaElement>()
watch(state, value => {
  if (value !== 'manual') return
  dialog.value?.showModal()
  field.value?.select()
}, { flush: 'post' })
</script>

<template>
  <div class="share-link" :class="`share-link--${variant}`">
    <code v-if="variant === 'full'" class="share__url" dir="ltr">{{ url }}</code>
    <a v-if="!inactive && url" class="share-link__open" :href="url" :title="url"
      :aria-label="`打开${label}（新窗口）`" target="_blank" rel="noopener noreferrer">
      <span v-if="variant === 'compact'" dir="ltr">{{ display || url }}</span>
      <span v-else>打开</span>
      <ArrowUpRight :size="15" aria-hidden="true" />
    </a>
    <code v-else-if="variant === 'compact'" class="share__url" dir="ltr" :title="url">{{ display || url }}</code>
    <button class="share-link__copy" type="button" :class="{ 'is-copied': state === 'copied' }"
      :disabled="disabled || !url" :aria-busy="state === 'copying'"
      :aria-label="'复制' + label" :title="state === 'copied' ? '已复制' : '复制' + label" @click="copy">
      <component :is="state === 'copied' ? Check : Copy" :size="15" aria-hidden="true" />
      <span aria-live="polite">{{ state === 'copied' ? '已复制' : '复制链接' }}</span>
    </button>
    <dialog v-if="state === 'manual'" ref="dialog" class="admin-modal" aria-label="手动复制链接" @close="reset">
      <strong>请手动复制链接</strong>
      <p>浏览器无法写入剪贴板，请复制下方的完整地址。</p>
      <textarea ref="field" class="input" rows="3" dir="ltr" :aria-label="label" :value="url" readonly @click="field?.select()" />
      <button type="button" class="button button--sm" @click="dialog?.close()">关闭</button>
    </dialog>
  </div>
</template>

<style scoped>
.share-link {
  --hit: var(--tap-size, 2.35rem);
  display: inline-flex;
  align-items: center;
  gap: .25rem;
  max-width: 100%;
  min-width: 0;
  vertical-align: middle;
  font-size: var(--text-sm);
  font-weight: 400;
}
.share-link--full { flex-wrap: wrap; }
.share__url {
  flex: 1 1 18rem;
  min-width: 0;
  padding: .45rem .65rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-input);
  color: var(--color-text-secondary);
  font: inherit;
  font-family: var(--font-mono);
  overflow-wrap: anywhere;
  user-select: all;
}
.share-link__open, .share-link__copy {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: .3rem;
  min-height: var(--hit);
  min-width: var(--hit);
  padding: .25rem .55rem;
  border: 0;
  border-radius: var(--radius-sm);
  color: var(--color-accent);
  background: transparent;
  font: inherit;
  white-space: nowrap;
  cursor: pointer;
}
.share-link__open svg, .share-link__copy { flex: none; }
.share-link__copy { color: var(--color-text-secondary); min-width: 6.2rem; }
.share-link__open:hover, .share-link__copy:enabled:hover {
  color: var(--color-accent-2);
  background: var(--color-accent-soft);
}
.share-link__copy:disabled { opacity: .55; cursor: not-allowed; }
.share-link__copy.is-copied { color: var(--color-ok); background: var(--color-ok-bg); }
.share-link--compact { font-size: inherit; }
.share-link--compact .share-link__open { padding-inline: 0 .2rem; }
.share-link--compact .share-link__open span, .share-link--compact .share__url {
  text-overflow: ellipsis;
  overflow: hidden;
  white-space: nowrap;
}
.share-link--compact .share__url { flex-basis: auto; padding: 0; border: none; background: transparent; font: inherit; }
.share-link--compact .share-link__copy { min-width: var(--hit); padding: 0; }
.share-link--compact .share-link__copy span {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip-path: inset(50%);
}
.admin-modal { width: min(92vw, 29rem); font-size: var(--text-sm); text-align: left; white-space: normal; }
.admin-modal p { margin: .5rem 0 .8rem; color: var(--color-text-muted); }
.admin-modal textarea { width: 100%; resize: vertical; font-family: var(--font-mono); overflow-wrap: anywhere; }
.admin-modal button { display: flex; margin: 1rem 0 0 auto; }
@media (max-width: 60rem), (pointer: coarse) {
  .share-link { --hit: 2.75rem; }
  .admin-modal textarea { font-size: 1rem; }
}
</style>
