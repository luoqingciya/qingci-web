<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { fetchAdminPosts } from '../api/blog'
import { fetchShares } from '../api/share'
import { fetchNotes, fetchTodos } from '../api/workspace'
import { settingsSections } from './settings/sections'
import { areaPath } from '../utils/nav'

type SearchLink = { label: string; path: string; keywords?: string }
const props = defineProps<{ groups: { title: string; links: SearchLink[] }[] }>()
const dialog = ref<HTMLDialogElement>()
const input = ref<HTMLInputElement>()
const keyword = ref('')
const term = computed(() => keyword.value.trim())
const sources = [
  { label: '文章', path: '/posts', load: fetchAdminPosts },
  { label: '动态', path: '/shares', load: fetchShares },
  { label: '待办', path: '/todos', load: fetchTodos },
  { label: '笔记', path: '/notes', load: fetchNotes },
]
const hits = ref<Record<string, { id: number; label: string }[]>>({})
const counts = ref<Record<string, string>>({})
const shortcuts: SearchLink[] = [
  { label: '写文章', path: '/posts/new' },
  { label: '发动态', path: '/shares/new' },
]
const settingsLinks = settingsSections.map(tab => ({
  group: '站点设置', label: tab.label, path: '/settings?tab=' + tab.key, keywords: tab.keywords,
}))
const links = computed(() => {
  const query = term.value.toLowerCase()
  const navigation = [{ title: '快捷操作', links: shortcuts }, ...props.groups]
    .flatMap(group => group.links.map(link => ({
      ...link, group: group.title,
      keywords: link.keywords ?? '',
    })))
  if (query) navigation.push(...settingsLinks)
  return navigation.filter(link =>
    [link.group, link.label, link.path, link.keywords].some(text => text.toLowerCase().includes(query)),
  )
})

// 导航匹配即时完成，内容检索防抖；任一分组失败不影响其他结果。
watch(term, (keyword, _, onCleanup) => {
  counts.value = {}
  hits.value = {}
  if (!keyword) return
  const request = new AbortController()
  const timer = window.setTimeout(() => {
    for (const source of sources) {
      source.load({ keyword, page_size: 3 }, request.signal).then(
        result => {
          if (request.signal.aborted) return
          counts.value[source.path] = result.total + ' 条'
          hits.value[source.path] = result.items.map(row => ({
            id: row.id,
            label: (('title' in row ? row.title : row.content) || '图片动态').slice(0, 90),
          }))
        },
        () => { if (!request.signal.aborted) counts.value[source.path] = '暂不可用' },
      )
    }
  }, 320)
  onCleanup(() => {
    request.abort()
    window.clearTimeout(timer)
  })
})

function open() {
  dialog.value?.showModal()
  input.value?.focus()
}

function shortcut(event: KeyboardEvent) {
  if (event.defaultPrevented || event.isComposing || event.altKey ||
      event.key !== '/' || document.querySelector('.shell--admin.writing, dialog[open], [aria-modal="true"]')) return
  if (event.target instanceof Element && event.target.closest('input, textarea, select, [contenteditable], .xterm') &&
      !(event.target.matches('input[type="search"]') && (event.ctrlKey || event.metaKey))) return
  event.preventDefault()
  if (!event.ctrlKey && !event.metaKey) {
    const local = Array.from(document.querySelectorAll<HTMLInputElement>('.shell--admin input[type="search"]:enabled'))
      .find(field => !field.closest('dialog') && field.getClientRects().length)
    if (local) {
      local.focus()
      return
    }
  }
  open()
}

function move(event: KeyboardEvent, step: number) {
  const list = dialog.value?.querySelectorAll<HTMLElement>('input, a')
  if (!list?.length || event.isComposing) return
  event.preventDefault()
  const index = Array.from(list).indexOf(document.activeElement as HTMLElement)
  list[(index + step + list.length) % list.length]?.focus()
}

function choose(event: KeyboardEvent) {
  if (event.isComposing) return
  event.preventDefault()
  // 每个内容分组都有跳转链接。回车应进入匹配项，避免还在搜索时跳到文章页。
  dialog.value?.querySelector<HTMLAnchorElement>('a.shortcut, a.hit')?.click()
}

const route = useRoute()
watch(() => route.fullPath, () => dialog.value?.close())
onMounted(() => window.addEventListener('keydown', shortcut))
onUnmounted(() => window.removeEventListener('keydown', shortcut))
</script>

<template>
  <button type="button" class="trigger" aria-label="全局搜索" aria-keyshortcuts="Control+/ Meta+/" @click="open">
    <svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
      <circle cx="10" cy="10" r="7" /><path d="m15 15 6 6" />
    </svg>
    <span>全局搜索</span><kbd>Ctrl /</kbd>
  </button>
  <Teleport to="body">
    <dialog ref="dialog" aria-label="后台全局搜索" @close="keyword = ''" @click.self="dialog?.close()"
      @keydown.esc.stop="!$event.isComposing && dialog?.close()"
      @keydown.down="move($event, 1)" @keydown.up="move($event, -1)">
      <div class="search-box">
        <header>
          <input ref="input" v-model="keyword" type="search" maxlength="100" aria-label="搜索功能和内容"
            placeholder="搜索功能、文章、笔记…" @keydown.enter="choose" />
          <button type="button" @click="dialog?.close()">关闭</button>
        </header>
        <div class="results">
          <p v-if="links.length">功能与操作</p>
          <RouterLink v-for="link in links" class="shortcut" :key="link.path" :to="areaPath('admin', link.path)"
            @click="dialog?.close()">{{ link.label }}<small>{{ link.group }}</small></RouterLink>
          <template v-if="term">
            <p role="status">{{ Object.keys(counts).length < sources.length ? '正在搜索内容…'
              : sources.some(source => hits[source.path]?.length) ? '搜索内容' : '未找到匹配内容' }}</p>
            <template v-for="source in sources" :key="source.path">
              <RouterLink
                :to="{ path: areaPath('admin', source.path), query: { keyword: term } }" @click="dialog?.close()">
                {{ source.label }}<small>{{ counts[source.path] ?? '检索中…' }}</small>
              </RouterLink>
              <RouterLink v-for="hit in hits[source.path]" :key="hit.id" class="hit"
                :to="['/posts', '/shares'].includes(source.path)
                  ? areaPath('admin', source.path + '/' + hit.id)
                  : { path: areaPath('admin', source.path), query: { keyword: term, selected: hit.id } }"
                @click="dialog?.close()">{{ hit.label }}</RouterLink>
            </template>
          </template>
        </div>
      </div>
    </dialog>
  </Teleport>
</template>

<style scoped>
.trigger, header, a {
  display: flex;
  align-items: center;
  gap: .55rem;
  padding: .5rem .7rem;
}
button, input {
  color: var(--color-text);
  background: transparent;
  border: 0;
  font: inherit;
}
button { cursor: pointer; }
.trigger {
  flex: none;
  margin:0;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-input);
  color: var(--color-text-muted);
  font-size: var(--text-sm);
}
kbd { margin-left:auto; font:inherit; font-size:.7rem; border:1px solid var(--color-border); border-radius:.3rem; padding:.02rem .35rem; }
@media(min-width:60.01rem) {
  .trigger { width:clamp(13rem,19vw,18rem); padding-block:.4rem; transition:border-color .18s, background .18s; }
}
.hit { padding-left: 1.5rem; color: var(--color-text-muted); font-size: var(--text-sm); overflow-wrap: anywhere; }
dialog {
  margin: auto;
  padding: 0;
  width: min(32rem, 94vw);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  background: var(--color-surface-elevated);
  box-shadow: var(--shadow-popover);
  color: var(--color-text);
}
dialog::backdrop { background: rgba(5, 7, 12, .65); }
header { padding: 1rem; border-bottom: 1px solid var(--color-border-soft); }
header input { flex: 1; min-width: 0; padding: .45rem; border-radius: var(--radius-sm); font-size: 1rem; }
header button { color: var(--color-accent); font-size: var(--text-sm); }
.results { max-height: 55dvh; overflow-y: auto; padding: .75rem; overscroll-behavior: contain; }
a { justify-content: space-between; border-radius: var(--radius-sm); min-height: 2.75rem; }
a:is(:focus, :hover), .trigger:hover { background: var(--color-accent-soft); color: var(--color-accent); }
small, p { font-size: var(--text-xs); color: var(--color-text-muted); }
p { margin: .5rem .7rem; }
@media (max-width: 48rem) {
  .trigger {
    position: sticky;
    left: 0;
    z-index: 1;
    background: var(--color-surface);
    box-shadow: -1rem 0 0 var(--color-surface);
    min-height: 2.5rem;
    margin: 0 .35rem 0 0;
  }
  .trigger span, kbd { display: none; }
}
</style>
