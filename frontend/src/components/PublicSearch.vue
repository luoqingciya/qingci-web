<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { ArrowUpRight, BookOpen, Compass, Search, X } from '@lucide/vue'
import { search } from '../api/search'
import { fetchPublicPortal, type PortalItem } from '../api/platform'
import { areaUrl, homeUrl, portalHref, postUrl } from '../utils/nav'
import { isCubeLink } from '../utils/portal'
import { useSiteStore } from '../stores/site'

const props = defineProps<{ pages: { label:string; href:string }[] }>()
const emit = defineEmits<{ close: [] }>()
const site = useSiteStore()
const dialog = ref<HTMLDialogElement>()
const input = ref<HTMLInputElement>()
const query = ref('')
const busy = ref(false)
const serviceError = ref(false)
const postError = ref(false)
const entries = ref<(PortalItem & { href: string })[]>([])
const posts = ref<{ label:string; href:string }[]>([])
const term = computed(() => query.value.trim().toLowerCase())
const results = computed(() => {
  const pages = props.pages.filter(p => p.label.toLowerCase().includes(term.value)).map(p => ({ ...p, kind:'页面' }))
  const services = entries.value.filter(item => [item.name,item.category,item.description,item.url]
    .some(s => s?.toLowerCase().includes(term.value))).slice(0, 5)
    .map(item => ({ label:item.name, href:item.href, kind:'服务' }))
  return [...posts.value.map(p => ({ ...p, kind:'文章' })), ...pages, ...services]
})
const allPosts = computed(() => areaUrl('blog','/search') + (term.value ? '?q=' + encodeURIComponent(query.value.trim()) : ''))

onMounted(async () => {
  dialog.value?.showModal()
  input.value?.focus()
  if (site.modules.enable_portal) {
    try {
      const homeOrigin = new URL(homeUrl('/'), window.location.origin).origin
      entries.value = (await fetchPublicPortal()).items.flatMap(item => {
        const href = portalHref(item.url)
        return href && !isCubeLink(item.url, homeOrigin) ? [{ ...item, href }] : []
      })
    } catch { serviceError.value = true }
  }
})

watch(term, (text, _, cleanup) => {
  posts.value = []
  postError.value = false
  busy.value = !!text && site.modules.enable_blog
  if (!busy.value) return
  let current = true
  const timer = window.setTimeout(async () => {
    try {
      const data = await search({ q:text, type:'post', limit:5 })
      if (current) posts.value = (data.groups.find(g => g.type === 'post')?.items ?? []).map(item => ({
        label:item.title.replace(/<\/?em>/gi, ''), href:postUrl(item.slug ?? item.id),
      }))
    } catch { if (current) postError.value = true }
    finally { if (current) busy.value = false }
  }, 210)
  cleanup(() => { current = false; clearTimeout(timer) })
})

function move(event: KeyboardEvent) {
  if (event.isComposing || !dialog.value) return
  const items = Array.from(dialog.value.querySelectorAll<HTMLElement>('input,a'))
  const i = items.indexOf(document.activeElement as HTMLElement)
  event.preventDefault()
  items[(i + (event.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length]?.focus()
}
function enter(event: KeyboardEvent) {
  if (event.isComposing) return
  dialog.value?.querySelector<HTMLAnchorElement>(term.value && site.modules.enable_blog ? '.all' : '.match')?.click()
}
</script>
<template>
  <Teleport to="body">
    <dialog ref="dialog" aria-label="全站搜索" @close="emit('close')" @click.self="dialog?.close()"
      @keydown.down="move" @keydown.up="move">
      <div class="bar">
        <Search :size="19" aria-hidden="true" />
        <input ref="input" v-model="query" type="search" autocomplete="off" maxlength="100" aria-label="站内关键词"
          :placeholder="site.modules.enable_blog ? '搜索文章、页面和服务' : '搜索页面和服务'" @keydown.enter="enter" />
        <button type="button" aria-label="关闭搜索" @click="dialog?.close()"><X :size="20" /></button>
      </div>
      <div class="matches">
        <p role="status">{{ busy ? '正在搜索文章…' : !results.length ? '未找到匹配内容' : term ? '匹配结果' : '快速前往' }}</p>
        <a v-for="item in results" :key="item.kind + item.href + item.label" class="match" :href="item.href"
          @click="dialog?.close()">
          <BookOpen v-if="item.kind === '文章'" :size="17" /><Compass v-else :size="17" />
          <span>{{ item.label }}</span><small>{{ item.kind }}</small>
        </a>
        <p v-if="postError || serviceError" role="status">{{ [postError && '文章', serviceError && '服务'].filter(Boolean).join('、') }}暂时无法检索</p>
      </div>
      <footer>
        <small>↑ ↓ 选择　Esc 关闭</small>
        <a v-if="site.modules.enable_blog" class="all" :href="allPosts">
          {{ term ? '查看全部文章结果' : '进入文章搜索' }} <ArrowUpRight :size="15" />
        </a>
      </footer>
    </dialog>
  </Teleport>
</template>
<style scoped>
dialog { margin:12svh auto auto; padding:0; width:min(35rem,94vw); max-height:82dvh; border:1px solid var(--color-border);
  border-radius:var(--radius-lg); color:var(--color-text); background:var(--color-surface-elevated); box-shadow:var(--shadow-modal); }
dialog[open] { display:flex; flex-direction:column; }
dialog::backdrop { background:#03050bb8; backdrop-filter:blur(5px); }
.bar,footer,a,button { display:flex; align-items:center; gap:.75rem; }
.bar,footer { flex:none; justify-content:space-between; padding:.55rem 1rem; }
.bar { border-bottom:1px solid var(--color-border-soft); color:var(--color-accent); }
input { flex:1; min-width:0; color:var(--color-text); background:transparent; border:0; font-size:1rem; padding:.5rem .2rem; }
button { color:var(--color-text-muted); background:none; border:0; cursor:pointer; justify-content:center; width:44px; height:44px; }
.matches { padding:.5rem; overflow:auto; overscroll-behavior:contain; }
a { min-height:44px; padding:.4rem .75rem; border-radius:var(--radius-sm); font-size:var(--text-sm); }
a:is(:focus-visible,:hover) { background:var(--color-hover); color:var(--color-accent); }
.match span { flex:1; min-width:0; overflow-wrap:anywhere; }
small,p { color:var(--color-text-muted); font-size:var(--text-xs); }
p { margin:.35rem .75rem; }
footer { border-top:1px solid var(--color-border-soft); flex-wrap:wrap; gap:.1rem; }
.all { padding-inline:.25rem; color:var(--color-accent); }
@media(max-height:32rem){dialog {margin-top:4dvh;max-height:92dvh;}footer{padding-block:0;}}
@media(prefers-reduced-motion:no-preference){ dialog[open] { animation:reader-enter .22s var(--ease-out); } }
</style>
