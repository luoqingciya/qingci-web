<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { shareText, type CopyFormat } from '../utils/shareText'
import { Check, Copy, Download, Image as ImageIcon, Link2, QrCode, Share2, X } from '@lucide/vue'
import type { PagePreview } from '../composables/usePageMeta'
import { useCopyLink } from '../composables/useCopyLink'
import { publicUrl } from '../utils/nav'

const props = defineProps<{ page: PagePreview }>()
const emit = defineEmits<{ close: [] }>()
const dialog = ref<HTMLDialogElement>()
const field = ref<HTMLTextAreaElement>()
const format = ref<CopyFormat>('url')
const options = [['url', '网址'], ['markdown', 'Markdown'], ['title', '标题和网址']] as const
const text = computed(() => shareText(format.value, props.page))
const { state, copy } = useCopyLink(() => text.value)
const mode = ref<'text' | 'qr' | 'poster'>('text')
const png = ref('')
const failure = ref(false)

watch([mode, () => props.page], async ([tab, page], _, cleanup) => {
  png.value = ''
  failure.value = false
  nativeError.value = false
  if (tab === 'text') return
  let active = true
  cleanup(() => { active = false })
  try {
    const { shareImage } = await import('../utils/shareImage')
    const image = await shareImage(page, tab === 'poster')
    if (active) png.value = image
  } catch {
    if (active) failure.value = true
  }
})
const hasShare = typeof navigator.share === 'function'
const nativeError = ref(false)
const host = computed(() => new URL(props.page.url).host)
const cover = ref(props.page.image)
const fallback = publicUrl('/lake-card.jpg')

watch(() => props.page.image, value => { cover.value = value })
watch(state, value => {
  if (value === 'manual') {
    field.value?.focus()
    field.value?.select()
  }
})
onMounted(() => dialog.value?.showModal())

function close() {
  // 原生 close 事件会延迟到下一帧，立即同步状态以便从另一入口重新打开。
  dialog.value?.close()
  emit('close')
}

async function send() {
  nativeError.value = false
  try {
    await navigator.share({ title: props.page.title, url: props.page.url })
    close()
  } catch (error) {
    if (!(error instanceof Error && error.name === 'AbortError')) nativeError.value = true
  }
}
</script>

<template>
  <Teleport to="body">
    <dialog ref="dialog" aria-label="分享此页" @cancel.prevent="close" @click.self="close">
      <section>
        <header>
          <strong><Share2 :size="17" aria-hidden="true" /> 分享此页</strong>
          <button class="close" type="button" aria-label="关闭分享" @click="close">
            <X :size="20" aria-hidden="true" />
          </button>
        </header>
        <div class="switch" role="group" aria-label="分享方式">
          <button :aria-pressed="mode === 'text'" @click="mode = 'text'"><Link2 :size="16" /> 链接</button>
          <button :aria-pressed="mode === 'qr'" @click="mode = 'qr'"><QrCode :size="16" /> 二维码</button>
          <button :aria-pressed="mode === 'poster'" @click="mode = 'poster'"><ImageIcon :size="16" /> 海报</button>
        </div>
        <template v-if="mode === 'text'">
        <article>
          <img v-if="cover" :src="cover" alt="" referrerpolicy="no-referrer"
            @error="cover = cover === fallback ? '' : fallback" />
          <div class="detail">
            <small dir="ltr">{{ host }}</small>
            <h2>{{ page.title }}</h2>
            <p v-if="page.description !== page.title">{{ page.description }}</p>
          </div>
        </article>
        <div class="switch formats" role="group" aria-label="复制格式">
          <button v-for="[key, label] in options" :key="key" :aria-pressed="format === key" @click="format = key">{{ label }}</button>
        </div>
        <label>
          <Link2 :size="17" aria-hidden="true" />
          <textarea ref="field" dir="ltr" readonly rows="2" aria-label="分享链接" :value="text"
            @focus="field?.select()" @click="field?.select()" />
        </label>
        <p v-if="state === 'manual' || nativeError" role="status">
          {{ state === 'manual' ? '浏览器未允许复制，请手动复制选中的链接。' : '无法打开系统分享，请复制链接。' }}
        </p>
        <div class="actions">
          <button type="button" autofocus class="button button--primary" :disabled="state === 'copying'" @click="copy">
            <component :is="state === 'copied' ? Check : Copy" :size="17" aria-hidden="true" />
            <span aria-live="polite">{{ state === 'copied' ? '已复制' : '复制链接' }}</span>
          </button>
          <button v-if="hasShare" type="button" class="button" @click="send">
            <Share2 :size="17" aria-hidden="true" /> 系统分享
          </button>
        </div>
        </template>
        <template v-else>
          <img v-if="png" class="generated" :class="mode" :src="png" :alt="mode === 'qr' ? '分享二维码' : '分享海报'" />
          <p v-else role="status">{{ failure ? '生成失败，请切换到链接分享。' : '正在本机生成…' }}</p>
          <a v-if="png" :href="png" class="button button--primary" :download="'qingci-' + mode + '.png'">
            <Download :size="17" /> 下载{{ mode === 'qr' ? '二维码' : '海报' }}
          </a>
        </template>
      </section>
    </dialog>
  </Teleport>
</template>

<style scoped>
dialog {
  margin: auto;
  padding: 0;
  width: min(26rem, 92vw);
  max-height: 90dvh;
  overscroll-behavior: contain;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  background: var(--color-surface-elevated);
  color: var(--color-text);
  box-shadow: var(--shadow-modal);
}
dialog::backdrop { background: #03050bb8; backdrop-filter: blur(5px); }
section { display: grid; grid-template-columns: minmax(0, 1fr); gap: 1rem; padding: .75rem 1.25rem 1.25rem; }
header, strong, label, .actions, .close { display: flex; align-items: center; gap: .55rem; }
header { justify-content: space-between; margin: 0 -.6rem -.5rem 0; }
strong svg, small { color: var(--color-accent); }
.close {
  color: var(--color-text-muted); background: none; cursor: pointer; justify-content: center;
  width: 44px; height: 44px; border: none; border-radius: 50%;
}
.close:hover { background: var(--color-hover); color: var(--color-text); }
article { overflow: hidden; border: 1px solid var(--color-border); border-radius: var(--radius-md); }
img { display: block; width: 100%; height: min(10.5rem, 24dvh); object-fit: cover; }
.detail { padding: .85rem 1rem 1rem; overflow-wrap: anywhere; }
small { font-size: var(--text-xs); letter-spacing: .03em; }
h2, p { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; overflow: hidden; }
h2 { font-size: 1.16rem; line-height: 1.45; margin: .3rem 0; }
p { margin: 0; color: var(--color-text-secondary); font-size: var(--text-sm); line-height: 1.65; }
label {
  padding: 0 .8rem; border: 1px solid var(--color-border); border-radius: var(--radius-sm);
  background: var(--color-input); color: var(--color-text-muted);
}
label:focus-within { border-color: var(--color-accent); }
textarea {
  flex: 1; min-width: 0; min-height: 44px; max-height: 7.5rem; field-sizing: content; resize: none;
  padding: .65rem 0; overflow-wrap: anywhere; border: 0; outline: 0; background: none;
  color: var(--color-text-secondary); font: inherit; font-size: 1rem; line-height: 1.45;
}
.switch { display: flex; padding: .2rem; background: var(--color-input); border-radius: var(--radius-md); }
.switch button {
  flex: 1; min-height: 44px; padding: 0 .15rem; background: transparent; border: 0; color: var(--color-text-secondary);
  display: flex; gap: .35rem; align-items: center; justify-content: center; border-radius: var(--radius-sm);
  font: inherit; font-size: var(--text-sm); cursor: pointer;
}
.switch button[aria-pressed=true] { color: var(--color-accent); background: var(--color-accent-soft); }
.formats { background: none; margin: -.35rem 0 -.6rem; }
.formats button { font-size: .82rem; }
.generated { margin: auto; width: auto; max-width: 100%; height: auto; max-height: 56dvh; object-fit: contain; border-radius: var(--radius-md); }
.generated.qr { width: min(17rem, 100%); }
.actions button { flex: 1; min-height: 44px; padding-inline: .4rem; }
@media (max-width: 22rem) { .actions { flex-direction: column; align-items: stretch; } }
@media (prefers-reduced-motion: no-preference) { dialog[open] { animation: reader-enter .22s var(--ease-out); } }
</style>
