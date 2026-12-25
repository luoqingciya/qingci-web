<script setup lang="ts">
import { computed, ref, watch, onUnmounted } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ArrowUp, ChevronRight, Download, File, FileText, Folder, FolderOpen, HardDrive, Image, LockKeyhole, RefreshCw, Search, X } from '@lucide/vue'
import ContentPage from '../../components/ContentPage.vue'
import { http } from '../../api/client'

type Entry = { name: string; dir: boolean; modified: number; size: number }
type Listing = { entries: Entry[]; roots: { id: string; name: string }[]; limited: boolean }
const route = useRoute()
const router = useRouter()
const listing = ref<Listing>({ entries: [], roots: [], limited: false })
const roots = computed(() => listing.value.roots.length ? listing.value.roots : [{id:'uploads',name:'上传文件'},{id:'sites',name:'托管站点'}])
const root = computed(() => String(route.query.root || 'uploads'))
const path = computed(() => String(route.query.path || ''))
const parts = computed(() => path.value ? path.value.split('/') : [])
const current = computed(() => roots.value.find(v => v.id === root.value)?.name || '目录')
const find = ref('')
const loading = ref(false)
const error = ref('')
const latest = ref(false)
const preview = ref<HTMLDialogElement>()
const imageFailed = ref(false)
const selected = ref<Entry>()
const text = ref('')
const collator = new Intl.Collator('zh-CN',{numeric:true})
const filtered = computed(() => {
  const q = find.value.trim().toLocaleLowerCase()
  return listing.value.entries.filter(e => e.name.toLocaleLowerCase().includes(q))
    .sort((a,b) => Number(b.dir)-Number(a.dir) || (latest.value ? b.modified-a.modified : 0) || collator.compare(a.name,b.name))
})
function navigate(id: string, dir='') {
  void router.push({path:route.path,query:{root:id,path:dir || undefined}})
}
const child = (name: string) => [...parts.value,name].join('/')
const image = (e: Entry) => /\.(png|jpe?g|gif|webp|ico)$/i.test(e.name)
const readable = (e: Entry) => /\.(txt|log|toml|csv|md|json|ya?ml|css|m?js|ts|html?|xml|svg|rs|vue|conf|ini|sh)$/i.test(e.name)
const address = (e: Entry, inline=false) => (import.meta.env.VITE_API_BASE ?? '/api') + '/platform/files/content?' +
  new URLSearchParams({root:root.value,path:child(e.name),preview:String(inline)})
const size = (n: number) => {
  const i = Math.min(4,Math.floor(Math.log(Math.max(n,1))/Math.log(1024)))
  return (n/1024**i).toFixed(i?1:0) + ' ' + ['B','KB','MB','GB','TB'][i]
}
const date = new Intl.DateTimeFormat('zh-CN',{dateStyle:'medium',timeStyle:'short'})
let request: AbortController | undefined
let reading: AbortController | undefined
function close() { reading?.abort(); selected.value = undefined; preview.value?.close() }
async function load() {
  close()
  request?.abort()
  const {signal} = request = new AbortController()
  error.value = ''
  loading.value = true
  listing.value.entries = []
  try {
    const data = await http.get<Listing>('/platform/files',{ params: {root:root.value,path:path.value},signal })
    if (!signal.aborted) listing.value = data
  } catch(e) {
    if (!signal.aborted) error.value = e instanceof Error ? e.message : '目录暂不可用'
  } finally { if (!signal.aborted) loading.value = false }
}
watch([root,path],()=>{find.value='';void load()},{immediate:true})
onUnmounted(()=>{request?.abort();reading?.abort()})
async function open(e: Entry) {
  if (e.dir) return navigate(root.value,child(e.name))
  imageFailed.value = false
  selected.value = e
  preview.value?.showModal()
  text.value = '此格式暂不支持预览，请下载查看。'
  if (image(e)) {
    text.value = e.size > 12 * 1024 * 1024 ? '图片超过 12 MB，请下载查看。' : '无法显示图片，请下载查看。'
    return
  }
  if (!readable(e)) return
  if (e.size > 262144) { text.value = '文本超过 256 KB，请下载查看。'; return }
  const {signal} = reading = new AbortController()
  text.value = '正在读取…'
  try {
    const res = await fetch(address(e,true),{credentials:'include',signal})
    if (!res.ok) throw Error()
    const body = await res.text()
    if (!signal.aborted) text.value = body || '空文件'
  } catch { if (!signal.aborted) text.value = '无法读取文件，请刷新重试。' }
}
</script>

<template>
  <ContentPage area="admin" title="文件浏览">
    <div class="browser">
      <header class="page-head">
        <div><h1 class="page-title">文件浏览</h1><p>浏览已授权的目录，预览或下载文件。</p></div>
        <span class="read"><LockKeyhole :size="14"/>只读</span>
      </header>
      <div class="controls">
        <div class="roots" role="group" aria-label="文件来源">
          <button v-for="r in roots" :key="r.id" :aria-pressed="root===r.id" @click="navigate(r.id)">
            <component :is="r.id==='host'?HardDrive:FolderOpen" :size="17"/>{{ r.name }}
          </button>
        </div>
        <label><Search :size="16"/><input v-model="find" type="search" aria-label="搜索当前目录" placeholder="搜索当前目录" /></label>
      </div>
      <section aria-label="目录内容" :aria-busy="loading">
        <nav aria-label="所在位置">
          <button :disabled="!path" aria-label="上一级" @click="navigate(root,parts.slice(0,-1).join('/'))"><ArrowUp :size="17"/></button>
          <div class="crumb"><button @click="navigate(root)">{{ current }}</button>
            <template v-for="(part,i) in parts" :key="i">
              <ChevronRight :size="14"/><button @click="navigate(root,parts.slice(0,i+1).join('/'))">{{ part }}</button>
            </template>
          </div>
          <button aria-label="刷新目录" title="刷新目录" @click="load"><RefreshCw :size="16"/></button>
        </nav>
        <div class="line legend"><button :aria-pressed="!latest" @click="latest=false">名称{{ !latest?' ↑':'' }}</button><button :aria-pressed="latest" @click="latest=true">修改时间{{ latest?' ↓':'' }}</button><span>大小</span></div>
        <div v-if="loading || error || !filtered.length" class="empty" role="status">
          <FolderOpen :size="34"/>{{ loading?'正在读取目录…':error || (find?'没有匹配的文件':'此目录为空') }}
          <button v-if="error" @click="navigate('uploads')">返回上传文件</button>
        </div>
        <div v-for="e in filtered" :key="e.name" class="line item">
          <button class="filename" :title="e.name" @click="open(e)">
            <component :is="e.dir?Folder:image(e)?Image:readable(e)?FileText:File" :class="{gold:e.dir}" :size="19"/>
            <span>{{ e.name }}</span>
          </button>
          <time>{{ date.format(e.modified*1000) }}</time>
          <span>{{ e.dir?'—':size(e.size) }}</span>
          <a v-if="!e.dir" download :href="address(e)" :aria-label="'下载 '+e.name" title="下载"><Download :size="17"/></a>
          <ChevronRight v-else :size="15" aria-hidden="true"/>
        </div>
        <footer>{{ filtered.length }} 项{{ listing.limited?' · 仅列出前 10,000 项':'' }}</footer>
      </section>
      <p v-if="!roots.some(r=>r.id==='host')">浏览宿主机文件可配置只读目录挂载，或在终端连接 SSH 后使用 SFTP。</p>
    </div>
    <dialog ref="preview" aria-labelledby="preview-name" @cancel="close">
      <template v-if="selected">
        <nav><strong id="preview-name">{{ selected.name }}</strong><a :href="address(selected)" download><Download :size="16"/>下载</a><button aria-label="关闭预览" @click="close"><X :size="18"/></button></nav>
        <img v-if="image(selected) && !imageFailed && selected.size<=12582912" @error="imageFailed=true" :src="address(selected,true)" :alt="selected.name" />
        <pre v-else>{{ text }}</pre>
      </template>
    </dialog>
  </ContentPage>
</template>

<style scoped>
.page-head {display:flex;align-items:flex-start;justify-content:space-between;gap:.5rem}
.page-head .read {flex-shrink:0;margin-top:.3rem;gap:.35rem}
.browser { display:grid;gap:1.25rem;grid-template-columns:minmax(0,1fr) }
p,footer,.read,.line { font-size:.85rem;color:var(--color-text-muted) }
p {margin:.4rem 0 0;line-height:1.7}
button,a,.read,.roots,.controls,nav,.crumb,label {display:flex;align-items:center;gap:.55rem}
button,a {color:inherit;background:transparent;min-height:44px;min-width:44px;border:0;padding:.5rem .7rem;justify-content:center;cursor:pointer;border-radius:10px;text-decoration:none}
button:disabled {opacity:.4;cursor:default}
button:not(:disabled):hover,a:hover,button[aria-pressed=true],.gold {color:var(--color-accent)}
.controls {justify-content:space-between;flex-wrap:wrap}
.roots,section,label,dialog {border:1px solid var(--color-border);border-radius:16px;background:var(--color-surface)}
.roots {padding:.2rem;gap:.1rem;flex-wrap:wrap;font-size:.88rem}
.roots [aria-pressed=true],.item:hover,nav button:hover,.legend {background:var(--color-surface-soft)}
label {padding-inline:1rem;color:var(--color-text-muted);font-size:.88rem}
input {min-width:0;background:transparent;color:var(--color-text);border:none;padding:.7rem 0;width:100%}
section {overflow:hidden}
nav {padding:.55rem;gap:.35rem}
.crumb {flex:1;flex-wrap:wrap;gap:0;font-size:.9rem;min-width:0}
.crumb button,nav strong {overflow-wrap:anywhere;min-width:0}
.line {display:grid;column-gap:.7rem;grid-template-columns:minmax(0,1fr) 12rem 6.5rem 44px;align-items:center;padding:0 .75rem;min-height:3.7rem;border-top:1px solid var(--color-border)}
.line :is(time,span) {font-variant-numeric:tabular-nums}
.line button {justify-self:start;max-width:100%;padding-inline:0}
.line>svg {justify-self:center}
.legend {min-height:2.8rem}
.filename {min-width:0;font-size:.95rem;color:var(--color-text);gap:.9rem;width:100%;justify-content:flex-start}
.filename span {overflow:hidden;white-space:nowrap;text-overflow:ellipsis}
svg {flex-shrink:0}
.empty {display:grid;justify-items:center;padding:4rem 1rem;color:var(--color-text-muted);gap:1rem}
footer {border-top:1px solid var(--color-border);padding:1rem}
dialog {width:min(760px,92vw);max-height:86dvh;padding:0;color:var(--color-text);background:var(--color-surface-modal)}
dialog::backdrop {background:#03050bb0}
dialog nav {position:sticky;top:0;background:var(--color-surface-modal);border-bottom:1px solid var(--color-border)}
dialog strong {margin-right:auto;padding-left:.75rem}
dialog a {white-space:nowrap;flex-shrink:0;color:var(--color-accent)}
pre {white-space:pre-wrap;word-break:break-word;padding:1rem}
img {max-width:100%;max-height:65dvh;margin:auto;display:block}
@media(max-width:720px){
 .browser {gap:1rem}
 .controls {gap:.7rem}
 .roots,label {width:100%}
 .roots {display:grid;grid-auto-flow:column;grid-auto-columns:1fr;font-size:.82rem}
 .roots button {padding-inline:.1rem;gap:.32rem;font-size:inherit}
 .roots svg {width:15px}
 .crumb button {padding-inline:.28rem}
 .line {padding-inline:.6rem}
 .line {grid-template-columns:minmax(0,1fr) 4.1rem 44px;min-height:3.4rem;font-size:.78rem}
 .line time,.legend button:nth-child(2){display:none}
 .filename {gap:.55rem;font-size:.88rem}
}
@media(max-width:360px){
 .roots svg {display:none}
 .page-head p {font-size:.78rem}
}
</style>
