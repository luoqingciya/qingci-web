<script setup lang="ts">
import { computed, defineAsyncComponent, onMounted, ref } from 'vue'
import { ArrowUpRight, Cable, KeyRound, MessagesSquare, Plus, RefreshCw, Route, ScrollText, Settings2, SlidersHorizontal } from '@lucide/vue'
import { gateway, type AiGateway, type Resource, type UsageRow } from '../../api/aiGateway'
import { API_BASE } from '../../api/client'
import AdminTabBar from '../../components/AdminTabBar.vue'
import AdminModal from '../../components/AdminModal.vue'
import ContentPage from '../../components/ContentPage.vue'
import CopyCode from '../../components/CopyCode.vue'
import SelectField from '../../components/SelectField.vue'
import PageState from '../../components/PageState.vue'
import GatewayEditor from '../../components/ai/GatewayEditor.vue'
import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
import { publicUrl } from '../../utils/nav'
import { formatDateTime } from '../../utils/format'

const Chat = defineAsyncComponent(() => import('../../components/ai/ChatPanel.vue'))
const tabs = [
  ['providers', '上游服务', Cable], ['routes', '模型路由', Route], ['keys', '访问密钥', KeyRound],
  ['chat', '对话测试', MessagesSquare], ['logs', '调用日志', ScrollText], ['connect', '客户端', SlidersHorizontal],
] as const
type Tab = typeof tabs[number][0]
const tab = ref<Tab>('providers')
const data = ref<AiGateway>()
const editor = ref<{ kind: Resource | 'settings'; id?: number }>()
const rows = ref<UsageRow[]>([])
const filter = ref('')
const error = ref('')
const busy = ref(false)
const result = ref('')
const token = ref('')
const dialog = useDialog()
const base = new URL(API_BASE + '/ai', publicUrl()).href
const link = publicUrl('/chat')
const alias = computed(() => data.value?.routes.find(i => i.is_default)?.alias || '未指定')
const routeNames = computed(() => new Map(data.value?.routes.map(i => [i.id, i.alias])))
const provider = (id: number) => data.value?.providers.find(p => p.id === id)
const available = computed(() => data.value?.routes.some(i => i.enabled && provider(i.provider_id)?.enabled))
const create = computed(() => tab.value === 'providers' ? '添加上游' : tab.value === 'routes' ? '添加路由' : '生成密钥')
const resource = computed(() => tab.value === 'providers' || tab.value === 'routes' || tab.value === 'keys' ? tab.value : null)
const usage = computed(() => {
  const s = data.value!.stats
  return [['请求', s.calls.toLocaleString()], ['消耗 Token', s.tokens.toLocaleString()], ['平均用时', s.latency_ms + ' ms'], ['失败', s.errors]]
})

async function run(action: () => Promise<void>) {
  if (busy.value) return
  busy.value = true
  result.value = error.value = ''
  try { await action() }
  catch (e) { error.value = e instanceof Error ? e.message : '操作失败' }
  finally { busy.value = false }
}
async function loadLogs(more = false) {
  const items = await gateway.logs(filter.value, more ? rows.value.at(-1)?.id : undefined)
  rows.value = more ? rows.value.concat(items) : items
  hasMore.value = items.length === 50
}
const hasMore = ref(false)
async function load() {
  data.value = await gateway.overview()
  if (tab.value === 'logs') await loadLogs()
}
function refresh() { return run(load) }
function select(t: Tab) {
  if (tab.value === t || busy.value) return
  tab.value = t
  error.value = result.value = ''
  if (t === 'logs' || t === 'keys') void refresh()
}
async function remove(kind: Resource | 'sessions' | 'logs', id: number | string, label: string) {
  const title = kind === 'logs' ? '清空调用日志和统计？' : '确认移除「' + label + '」？'
  if (!await dialog.confirm({ title, message: '操作立即生效，无法撤销。', tone: 'danger', confirmText: '确认移除' })) return
  await run(async () => {
    if (kind === 'logs') await gateway.clear()
    else await gateway.remove(kind, id)
    await load()
  })
}
function test(id: number, model = '') {
  return run(async () => {
    const reply = await gateway.test(id, model)
    result.value = (provider(id)?.name || '') + ' · ' + reply.latency_ms + ' ms · ' + (reply.models.slice(0, 6).join('、') || '连接成功')
  })
}
function issue() {
  return run(async () => {
    token.value = (await gateway.issue()).key
    await load()
  })
}
onMounted(() => { setPageMeta({ title: 'AI 网关' }); void refresh() })
</script>

<template>
  <ContentPage area="admin">
    <header class="head">
      <div>
        <h1 class="title">{{ data?.settings.name || 'AI 网关' }}</h1>
        <p class="hint">默认模型 · {{ alias }} <span v-if="data?.settings.assistant"> · 已接入站内助手</span></p>
      </div>
      <div class="actions">
        <button class="button" :disabled="busy || !data" @click="editor = { kind: 'settings' }"><Settings2 :size="16" />设置</button>
        <button class="button" :disabled="busy" @click="refresh"><RefreshCw :size="16" />刷新</button>
      </div>
    </header>
    <PageState v-if="!data && !error" kind="loading" title="正在读取网关配置…" />
    <p v-if="error" role="alert" class="hint hint--error">{{ error }}</p>
    <template v-if="data">
      <section v-show="tab !== 'chat'" class="metrics" aria-label="近 24 小时统计">
        <div v-for="[label, value] in usage" :key="label">
          <span>{{ label }}<small v-if="label === '请求'"> · 24 小时</small></span><strong>{{ value }}</strong>
        </div>
      </section>
      <AdminTabBar role="group" aria-label="网关功能">
        <button v-for="[key, label, icon] in tabs" :key="key" class="form-tab" :aria-pressed="tab === key" :disabled="busy" @click="select(key)">
          <component :is="icon" :size="16" />{{ label }}
        </button>
      </AdminTabBar>
      <p v-if="result" class="hint hint--ok" role="status">{{ result }}</p>
      <section v-if="resource" class="toolbar">
        <p class="hint">{{ tab === 'providers' ? '先添加上游服务，再用路由为模型设置别名。' : tab === 'routes' ? '客户端只需知道别名。试用会发起一次简短的模型请求。' : '每台设备使用独立密钥，可分别限流或撤销。' }}</p>
        <button v-if="tab !== 'routes' || data.providers.length" class="button button--primary" :disabled="busy" @click="editor = { kind: resource }"><Plus :size="16" />{{ create }}</button>
        <button v-else class="button" @click="select('providers')">先添加上游</button>
      </section>
      <section v-if="tab === 'providers'">
        <PageState v-if="!data.providers.length" kind="empty" :icon="Cable" title="尚未连接模型服务" description="支持 OpenAI 兼容接口、Gemini 和 Claude，可选择预设或填写自己的服务地址。" />
        <article v-for="p in data.providers" :key="p.id" class="item">
          <div><h3>{{ p.name }} <small>{{ !p.enabled ? '已停用' : p.has_key ? '密钥已保存' : '无密钥' }}</small></h3>
            <p>{{ p.base_url }} · {{ p.timeout_sec }} 秒</p><p v-if="p.notes">{{ p.notes }}</p></div>
          <div class="actions">
            <button class="button button--sm" :disabled="busy" @click="test(p.id)">测连通</button>
            <button class="button button--sm" @click="editor = { kind: 'providers', id: p.id }">编辑</button>
            <button class="link" :disabled="busy" @click="remove('providers', p.id, p.name)">删除</button>
          </div>
        </article>
      </section>
      <section v-else-if="tab === 'routes'">
        <PageState v-if="!data.routes.length" kind="empty" :icon="Route" title="暂无模型路由" />
        <article v-for="r in data.routes" :key="r.id" class="item">
          <div><h3>{{ r.alias }} <small v-if="r.is_default">默认</small><small v-if="!r.enabled || !provider(r.provider_id)?.enabled">已停用</small></h3>
            <p>{{ provider(r.provider_id)?.name }} · {{ r.upstream_model }}</p></div>
          <div class="actions">
            <button class="button button--sm" :disabled="busy || !r.enabled || !provider(r.provider_id)?.enabled" @click="test(r.provider_id, r.upstream_model)">试用</button>
            <button class="button button--sm" @click="editor = { kind: 'routes', id: r.id }">编辑</button>
            <button class="link" :disabled="busy" @click="remove('routes', r.id, r.alias)">删除</button>
          </div>
        </article>
      </section>
      <section v-else-if="tab === 'keys'">
        <article v-for="k in data.keys" :key="k.id" class="item">
          <div><h3>{{ k.name }} <small>{{ k.prefix }}… · {{ k.enabled ? (k.rate_limit_rpm || '不限') + ' 次/分钟' : '已停用' }}</small></h3>
            <p>{{ k.route_ids.length ? k.route_ids.map(id => routeNames.get(id) || '已删除').join('、') : '全部模型' }} · {{ k.last_used_at ? '最近使用 ' + formatDateTime(k.last_used_at + 'Z') : '尚未使用' }}</p></div>
          <div class="actions">
            <button class="button button--sm" @click="editor = { kind: 'keys', id: k.id }">编辑</button>
            <button class="link" :disabled="busy" @click="remove('keys', k.id, k.name)">撤销</button>
          </div>
        </article>
        <div class="toolbar"><div><h3>临时密钥</h3><p class="hint">限当前 IP，最多 24 小时，管理员会话结束时失效。可访问所有模型。</p></div>
          <div class="actions">
            <button class="button button--sm" :disabled="busy" @click="issue">签发临时密钥</button>
            <button v-if="data.sessions.length" class="link" :disabled="busy" @click="remove('sessions', 'all', '全部临时密钥')">全部撤销</button>
          </div>
        </div>
        <article v-for="s in data.sessions" :key="s.id" class="item">
          <div><h3>{{ s.id.slice(0, 6) }} · {{ s.ip }}</h3><p>{{ new Date(s.expires_at * 1000).toLocaleString() }} 到期</p></div>
          <button class="link" :disabled="busy" @click="remove('sessions', s.id, '临时密钥')">撤销</button>
        </article>
      </section>
      <template v-else-if="tab === 'chat'">
        <Chat v-if="available" admin />
        <PageState v-else kind="empty" title="请先启用一个模型路由" action-label="配置模型" @action="select('routes')" />
      </template>
      <section v-else-if="tab === 'logs'">
        <div class="toolbar">
          <SelectField v-model="filter" aria-label="按模型筛选" :disabled="busy"
            :options="[{ value: '', label: '全部模型' }, ...data.routes.map(r => ({ value: r.alias, label: r.alias }))]"
            @update:model-value="run(() => loadLogs())" />
          <button class="link" :disabled="busy || !data.stats.calls && !rows.length" @click="remove('logs', '', '')">清空日志</button>
        </div>
        <p class="hint">只记录调用元数据，不记录密钥、提问和回答。日志保留约 30 天，最多约 5 万条。</p>
        <PageState v-if="!rows.length && !busy" kind="empty" title="暂无调用记录" />
        <article v-for="l in rows" :key="l.id" class="item">
          <div><h3>{{ l.alias || '未匹配' }} <small>{{ l.provider }} · {{ l.streaming ? '流式' : '普通' }}</small></h3>
            <p>{{ formatDateTime(l.created_at) }} · {{ l.client }} {{ l.ip }}</p></div>
          <p><strong :class="{ 'hint--error': l.status >= 400 }">{{ l.status }}</strong> · {{ l.latency_ms }} ms · 输入 {{ l.prompt_tokens }} / 输出 {{ l.completion_tokens }}</p>
        </article>
        <button v-if="hasMore" class="button" :disabled="busy" @click="run(() => loadLogs(true))">加载更多</button>
      </section>
      <section v-else class="connect">
        <a :href="link" target="_blank" rel="noopener" class="link">打开网页对话 <ArrowUpRight :size="16" /></a>
        <CopyCode title="OpenAI 兼容 Base URL" :text="base" />
        <p class="hint">Rust 命令行客户端需要先安装 Cargo。安装后用 ai login 输入网关地址和设备密钥。</p>
        <CopyCode title="Linux / macOS" :text="'curl -fsS ' + base + '/client/install.sh | sh -s -- ' + base" />
        <CopyCode title="Windows PowerShell" :text="'&amp; ([scriptblock]::Create((irm ' + base + '/client/install.ps1))) ' + base" />
        <CopyCode title="登录命令" :text="'ai login ' + base" />
        <CopyCode title="纯文本调用 · 请先设置环境变量 AI_KEY" :text="'curl -N -H &quot;X-API-Key: $AI_KEY&quot; ' + base + '/ask --data-binary &quot;你好&quot;'" />
        <p class="hint">设备使用独立密钥。模型填写上方配置的别名，省略时使用默认路由。</p>
      </section>
    </template>
    <GatewayEditor v-if="editor && data" :data="data" :kind="editor.kind" :id="editor.id" @saved="refresh" @close="editor = undefined" />
    <AdminModal v-if="token" :busy="false" title="临时密钥" @close="token = ''">
      <CopyCode title="仅显示一次" secret :text="token" />
    </AdminModal>
  </ContentPage>
</template>

<style scoped>
.head,.item,.toolbar,.actions { display:flex; align-items:center; flex-wrap:wrap; gap:.7rem; min-width:0 }
.head,.item,.toolbar { justify-content:space-between }
.head { margin-bottom:1.1rem }
.title,h3,p { margin:0; overflow-wrap:anywhere }
h3 { font-size:1rem }
h3 small { color:var(--color-accent); margin-left:.4rem; font-size:.8rem; font-weight:500 }
.metrics { display:grid; grid-template-columns:repeat(4,minmax(0,1fr)); border-block:1px solid var(--color-border-soft); padding:1rem 0; gap:1rem; margin-bottom:1rem }
.metrics span,.item p { font-size:var(--text-sm); color:var(--color-text-muted) }
.metrics strong { display:block; font-size:1.3rem; margin-top:.25rem; font-variant-numeric:tabular-nums }
.item,.toolbar { padding-block:1rem }
.item { border-top:1px solid var(--color-border-soft) }
.item > div:first-child { flex:1 1 18rem; min-width:0 }
.item p { margin:.25rem 0 0 }
.actions { gap:.5rem }
.link { min-height:2.75rem; display:inline-flex; gap:.3rem; align-items:center }
.connect { display:grid; grid-template-columns:minmax(0,1fr); gap:1rem }
@media(max-width:42rem){ .metrics { grid-template-columns:repeat(2,minmax(0,1fr)) } .actions .button { min-height:44px } }
</style>
