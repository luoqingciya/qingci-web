<script setup lang="ts">
import { ref, computed, watch, onMounted, onUnmounted, nextTick } from 'vue'
import { ArrowDownToLine, Copy, Pause, Play, RefreshCw, WrapText } from '@lucide/vue'
import { fetchRuntimeLogs, logDownloadUrl, type RuntimeLogsResult, type LogSource } from '../../api/ops'
import { downloadLog } from '../../utils/download'
import { useDialog } from '../../composables/useDialog'
import { useToast } from '../../composables/useToast'
import SelectField from '../SelectField.vue'

const sources = [['app','应用'],['gateway','Rust 网关'],['nginx_error','Nginx 错误'],['nginx_access','Nginx 访问']] as const
const levels = [['','全部'],['ERROR','错误'],['WARNING','警告'],['INFO','信息'],['DEBUG','调试'],['OTHER','其他']] as const
const toast = useToast()
const dialog = useDialog()
const result = ref<RuntimeLogsResult>()
const source = ref<LogSource>('app')
const limit = ref(200)
const query = ref('')
const level = ref('')
const compact = ref(true)
const wrap = ref(true)
const live = ref(false)
const loading = ref(false)
const last = ref('')
const error = ref('')
const output = ref<HTMLElement>()
function parseAccess(line: string) {
  const match = /^(\S+) .*?\[([^\]]+)\] "(\S+) (.*?) HTTP\/[\d.]+" (\d{3}) /.exec(line)
  if (!match) return null
  const [,ip,stamp,method,path,status] = match
  return { ip, stamp, time:stamp?.match(/\d\d:\d\d:\d\d/)?.[0], method, path, status }
}
const entries = computed(() => (result.value?.lines ?? []).map((line, index) => ({
  line, index, access: source.value === 'nginx_access' ? parseAccess(line) : null, severity: result.value?.levels?.[index] ?? 'OTHER',
})).filter(e => e.line.toLowerCase().includes(query.value.trim().toLowerCase())))
const rows = computed(() => entries.value.filter(r => !level.value || level.value === r.severity))
const filters = computed(() => levels.map(([key, title]) => ({
  key, title, count: key ? entries.value.filter(e => e.severity === key).length : entries.value.length,
})))
function bottom() {
  const el = output.value
  if (el) el.scrollTop = el.scrollHeight
}
function pauseOnScroll() {
  const el = output.value
  if (el && el.scrollHeight - el.scrollTop - el.clientHeight > 32) live.value = false
}
let version = 0
async function load() {
  const id = ++version
  loading.value = true
  try {
    const data = await fetchRuntimeLogs({source:source.value, lines:limit.value})
    if (id !== version) return
    result.value = data
    last.value = new Date().toLocaleTimeString('zh-CN')
    error.value = ''
    await nextTick()
    bottom()
  } catch (e) {
    if (id === version) {
      error.value = e instanceof Error ? e.message : '读取失败'
      live.value = false
    }
  } finally {
    if (id === version) loading.value = false
  }
}
function toggleLive() {
  live.value = !live.value
  if (live.value) void load()
}
async function copy(text: string) {
  try { await navigator.clipboard.writeText(text); toast.success('已复制该行') }
  catch { toast.error('复制失败，请手动选择文本') }
}
async function original() {
  const url = logDownloadUrl(source.value)
  if (await dialog.confirm({title:'下载完整原始日志',message:'原始文件不应用筛选或字段遮盖，可能包含凭据、地址等敏感信息。请妥善保管。',confirmText:'下载原件'})) {
    window.location.assign(url)
  }
}
watch([source,limit], () => {
  result.value = undefined
  last.value = ''
  void load()
}, {immediate:true})
watch([level, query, wrap, compact], () => { void nextTick(bottom) })
let timer: number
onMounted(() => {
  timer = window.setInterval(() => {
    if (live.value && !loading.value && !document.hidden) void load()
  },3000)
})
onUnmounted(() => { ++version; clearInterval(timer) })
</script>

<template>
  <section class="viewer">
    <header>
      <button v-for="[key,name] in sources" :key="key" type="button" :aria-pressed="source === key"
        @click="source = key">{{ name }}</button>
    </header>
    <div class="tools">
      <input v-model="query" type="search" placeholder="搜索当前日志、路径或 IP" aria-label="搜索当前日志" />
      <SelectField v-model="limit" aria-label="显示行数" :options="[100,200,500,1000].map(value => ({value,label:'最近 ' + value + ' 行'}))" />
      <button type="button" :aria-pressed="live" :disabled="loading && !live" title="每 3 秒刷新，向上滚动时暂停" @click="toggleLive">
        <Pause v-if="live" :size="14"/><Play v-else :size="14"/> {{ live ? '暂停跟随' : '实时跟随' }}
      </button>
      <button v-if="source === 'nginx_access'" :aria-pressed="compact" @click="compact = !compact">精简视图</button>
      <button aria-label="刷新日志" title="刷新日志" :disabled="loading" @click="load"><RefreshCw :size="16"/></button>
      <button aria-label="自动换行" title="自动换行" :aria-pressed="wrap" @click="wrap = !wrap"><WrapText :size="16"/></button>
      <button aria-label="跳至最新" title="跳至最新" @click="bottom"><ArrowDownToLine :size="16"/></button>
    </div>
    <div class="levels">
      <button v-for="f in filters" :key="f.key" :aria-pressed="level === f.key" :data-level="f.key" @click="level=f.key">
        {{ f.title }} <b>{{ f.count }}</b>
      </button>
    </div>
    <p v-if="error" role="alert">{{ error }} · 已停止刷新</p>
    <div ref="output" class="output" :class="{wrap}" tabindex="0" role="region" aria-label="日志内容" @scroll="pauseOnScroll">
      <p v-if="!rows.length">{{ loading ? '正在读取…' : result?.origin === 'missing' ? '当前部署未提供此日志文件' : '暂无匹配日志' }}</p>
      <div v-for="r in rows" :key="r.index" class="line" :data-level="r.severity">
        <span>{{ r.index + 1 }}</span>
        <b>{{ r.severity === 'WARNING' ? 'WARN' : r.severity }}</b>
        <details v-if="r.access && compact" :key="r.line">
          <summary title="展开完整日志行">
            <time :title="r.access.stamp">{{ r.access.time }}</time>
            <em :title="r.access.ip">{{ r.access.ip }}</em>
            <strong>{{ r.access.status }}</strong>
            <span>{{ r.access.method }}</span>
            <code>{{ r.access.path }}</code>
          </summary>
          <code>{{ r.line }}</code>
        </details>
        <code v-else>{{ r.line }}</code>
        <button aria-label="复制该行" title="复制该行" @click="copy(r.line)"><Copy :size="14"/></button>
      </div>
    </div>
    <footer>
      <span :title="result?.path">{{ result?.origin === 'memory' ? '进程内存' : source }} · {{ rows.length }} / {{ result?.line_count ?? 0 }} 行 {{ last && '· ' + last }}</span>
      <button :disabled="!rows.length" @click="downloadLog(source,rows.map(r=>r.line))">导出筛选结果</button>
      <button v-if="result?.origin === 'file'" @click="original">下载原件</button>
    </footer>
  </section>
</template>

<style scoped>
.viewer{border:1px solid var(--color-border-soft);border-radius:var(--radius-md);background:var(--color-surface);min-width:0;padding:clamp(.6rem,1.6vw,1.2rem);font-size:var(--text-sm)}
header,.tools,.levels,footer,button{display:flex;align-items:center;gap:.35rem;flex-wrap:wrap}
button{font:inherit;background:transparent;color:inherit;padding:.4rem .6rem;border:0;border-radius:var(--radius-sm);cursor:pointer;min-height:2.2rem}
button:disabled{opacity:.5;cursor:default}
button:hover,button[aria-pressed=true]{background:color-mix(in srgb,var(--color-accent) 11%,transparent);color:var(--color-accent)}
input{font:inherit;color:inherit;flex:1 1 14rem;min-width:0;border-radius:var(--radius-sm);border:1px solid var(--color-border);padding:.62rem .75rem;background:var(--color-input)}
.tools{margin:1rem 0 .6rem}
.tools :deep(.select-field){width:auto;max-width:100%}
.levels,footer{color:var(--color-text-muted);font-size:var(--text-xs)}
.output{margin:.55rem 0;height:clamp(18rem,52vh,48rem);overflow:auto;overscroll-behavior:contain;background:#10141c;color:#d8e1ec;border-radius:var(--radius-sm);padding-block:.5rem;overflow-anchor:none;font:12px/1.75 ui-monospace,monospace}
.line{display:grid;grid-template-columns:4ch 5ch minmax(0,1fr) 2rem;gap:.9em;padding:.18rem .5rem}
.line:hover{background:#ffffff0a}
.line > span{text-align:right;color:#8996aa;user-select:none}
.line b{color:#87c7ca;user-select:none;font-weight:500}
.line[data-level=OTHER] b{color:#8996aa}
[data-level=ERROR] b{color:#e35e71}
[data-level=WARNING] b{color:#cb9035}
.output [data-level=WARNING] b{color:#f0c980}
.output [data-level=ERROR] b{color:#ff91a3}
.line code{font:inherit;white-space:pre-wrap;overflow-wrap:anywhere;background:none;padding:0;color:inherit}
.output:not(.wrap) .line{min-width:100%;width:max-content;grid-template-columns:4ch 5ch auto 2rem}
.output:not(.wrap) code{white-space:pre}
.line button{padding:0;min-height:1.4rem;align-self:start;justify-content:center;color:#9da9bc}
details summary{display:grid;grid-template-columns:9ch 16ch 4ch 7ch minmax(0,1fr);gap:.7rem;cursor:pointer;align-items:baseline}
details summary::after{content:'›';position:absolute;right:0;opacity:.55}
details summary{position:relative;padding-right:1rem}
details[open] summary::after{transform:rotate(90deg)}
summary time,summary em{color:#a1b0c7;font-style:normal;overflow:hidden;text-overflow:ellipsis}
summary span{color:#bda8f3}
summary strong{color:#86d9b2}
[data-level=ERROR] strong{color:#ff91a3}
[data-level=WARNING] strong{color:#f0c980}
details[open] > code{display:block;padding:.6rem .8rem;margin:.4rem 0;background:#1b212f;border-radius:.4rem;color:#c7d1df}
@media(max-width:850px){details summary{grid-template-columns:9ch 1fr 4ch 6ch;gap:.25rem}summary code{grid-column:1/-1}}
@media(max-width:480px){details summary{grid-template-columns:9ch 4ch auto}summary em{grid-column:1/-1;grid-row:2}}
footer span{margin-right:auto}
p{text-align:center;padding:2rem 0}
@media(max-width:600px){.line{grid-template-columns:5ch minmax(0,1fr) 1.5rem;gap:.5rem}.wrap .line > span{display:none}.levels button,.tools button{padding:.32rem}.tools input{flex-basis:100%}}
</style>
