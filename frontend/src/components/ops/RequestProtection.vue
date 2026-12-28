<script setup lang="ts">
import { computed, onActivated, onDeactivated, ref, shallowRef } from 'vue'
import { RefreshCw, ShieldBan } from '@lucide/vue'
import {
  fetchRequestProtection, releaseContentBan, saveRequestProtection,
  type RequestPolicy, type RequestProtection,
} from '../../api/ops'
import { useDialog } from '../../composables/useDialog'
import { useToast } from '../../composables/useToast'
import { useVisiblePolling } from '../../composables/useVisiblePolling'

const fields = [
  ['content_per_minute', '公开内容 / 分钟', 10, 6000],
  ['content_burst', '内容突发容量', 5, 300],
  ['search_per_minute', '搜索 / 分钟', 5, 600],
  ['api_per_second', '常规接口 / 秒', 10, 300],
  ['strike_limit', '一分钟内超限次数', 3, 200],
  ['cooldown_minutes', '限制时长（分钟）', 1, 60],
] as const
const toast = useToast()
const dialog = useDialog()
const snapshot = shallowRef<RequestProtection>()
const rules = ref<RequestPolicy>()
const dirty = computed(() => {
  const saved = snapshot.value?.rules
  return saved && (saved.block_collectors !== rules.value?.block_collectors ||
    fields.some(([key]) => saved[key] !== rules.value?.[key]))
})
const error = ref('')
const busy = ref(false)
const pending = ref(false)
const query = ref('')
const filter = ref('')
const active = ref(false)
const elapsed = ref(0)
let received = 0
let serial = 0
const rows = computed(() => snapshot.value?.bans.filter(item => item.remaining > elapsed.value) ?? [])
function remaining(seconds: number) {
  const left = seconds - elapsed.value
  return Math.floor(left / 60) + ' 分 ' + left % 60 + ' 秒'
}
async function load() {
  const id = ++serial
  pending.value = true
  try {
    const data = await fetchRequestProtection(filter.value)
    if (id !== serial) return
    if (!dirty.value) rules.value = { ...data.rules }
    snapshot.value = data
    received = Date.now()
    elapsed.value = 0
    error.value = ''
  } catch (e) {
    if (id === serial) error.value = e instanceof Error ? e.message : '防护状态读取失败'
  } finally {
    if (id === serial) pending.value = false
  }
}
function search() {
  filter.value = query.value.trim()
  void load()
}
async function update(ip?: string) {
  if (!rules.value || busy.value) return
  if (ip && !await dialog.confirm({
    title: '解除内容访问限制？',
    message: ip + ' 将立即恢复内容访问。登录保护和 Nginx 黑名单仍独立生效。',
    confirmText: '确认解除',
  })) return
  busy.value = true
  ++serial
  try {
    if (ip) {
      await releaseContentBan(ip)
      toast.success('已解除内容访问限制')
    } else {
      const saved = await saveRequestProtection({ ...rules.value })
      rules.value = { ...saved }
      if (snapshot.value) snapshot.value = { ...snapshot.value, rules: saved }
      toast.success('访问防护规则已生效')
    }
  } catch (e) {
    toast.error(e instanceof Error ? e.message : '操作失败')
  } finally {
    await load()
    busy.value = false
  }
}
onActivated(() => { active.value = true })
onDeactivated(() => { active.value = false })
useVisiblePolling(active, 15000, () => {
  if (!busy.value && !pending.value) void load()
})
useVisiblePolling(computed(() => active.value && !!snapshot.value?.bans.length), 1000, () => {
  elapsed.value = Math.max(0, Math.floor((Date.now() - received) / 1000))
})
</script>

<template>
  <section class="access-guard">
    <header>
      <h2><ShieldBan :size="19" /> 访问防护</h2>
      <button class="button button--sm" :disabled="pending || busy" @click="load">
        <RefreshCw :size="14" /> 刷新
      </button>
    </header>
    <p v-if="error" role="alert">{{ error }}，请刷新后重试。</p>
    <p v-if="!snapshot && pending" role="status">正在读取访问防护规则…</p>
    <template v-if="snapshot && rules">
      <section class="panel">
        <div class="stats">
          <span>采集器拦截<strong>{{ snapshot.denied }}</strong></span>
          <span>超限请求<strong>{{ snapshot.throttled }}</strong></span>
          <span>受限 IP<strong>{{ snapshot.total }}</strong></span>
        </div>
        <p>仅统计当前网关进程，重启后计数和临时限制清空。规则会保留。</p>
        <form class="actions" @submit.prevent="search">
          <input v-model="query" type="search" aria-label="查找受限 IP" placeholder="输入 IP 或地址片段" maxlength="45" />
          <button class="button button--sm" :disabled="busy || pending">查找</button>
          <button v-if="filter" class="button button--sm" type="button" :disabled="busy" @click="query = ''; search()">全部</button>
        </form>
        <p v-if="!rows.length">{{ filter ? '没有匹配的受限 IP' : '当前没有受限的 IP' }}</p>
        <article v-for="row in rows" :key="row.ip">
          <code>{{ row.ip }}</code>
          <span>{{ row.reason }}</span>
          <span>剩余 {{ remaining(row.remaining) }}</span>
          <button class="button button--sm" :disabled="busy" @click="update(row.ip)">解除限制</button>
        </article>
        <p v-if="snapshot.total > 100">最多显示 100 条，可按 IP 查找。</p>
      </section>
      <form class="panel" @submit.prevent="update()">
        <h2>反爬与限流规则</h2>
        <label class="toggle">
          <input v-model="rules.block_collectors" type="checkbox" :disabled="busy" />
          拦截已知采集器
        </label>
        <p>依据请求标识拒绝以下采集器读取公开内容，并同步更新 robots.txt。其他客户端仍受频率限制。</p>
        <small>{{ snapshot.collectors.join(' · ') }}</small>
        <div class="fields">
          <label v-for="[key,label,min,max] in fields" :key="key">{{ label }}
            <input v-model.number="rules[key]" type="number" :min="min" :max="max" required :disabled="busy" />
            <small>{{ min }} – {{ max }}</small>
          </label>
        </div>
        <p>同一 IP 共享内容额度，搜索还受独立限制，最多突发 6 次。持续超限只暂停内容和搜索访问。常规接口突发容量为每秒额度的 3 倍。考试作答和 Git 推送独立处理。</p>
        <p>修改规则会重置未受限 IP 的计数，已有临时限制按原时间到期。</p>
        <footer class="actions">
          <button type="button" class="button button--sm" :disabled="busy" @click="rules = { ...snapshot.defaults }">填入默认值</button>
          <button class="button button--sm button--primary" :disabled="busy || !dirty">保存访问规则</button>
        </footer>
      </form>
    </template>
  </section>
</template>

<style scoped>
.access-guard, .panel, .fields, .stats, label { display:grid; min-width:0; gap:1rem }
.panel { padding:clamp(1rem,2vw,1.5rem); background:var(--color-surface); border:1px solid var(--color-border-soft); border-radius:var(--radius-md) }
header, h2, .actions, article, .toggle { display:flex; align-items:center; gap:.65rem; flex-wrap:wrap }
header, article { justify-content:space-between }
article { border-top:1px solid var(--color-border-soft); padding-top:1rem; overflow-wrap:anywhere }
h2, p { margin:0 }
h2 { font-size:1rem }
.panel, .stats { font-size:var(--text-sm) }
.stats { display:grid; grid-template-columns:repeat(3,1fr); gap:.5rem }
strong { display:block; margin-top:.4rem; font-size:var(--text-lg); color:var(--color-accent); font-variant-numeric:tabular-nums }
p, small { color:var(--color-text-muted); font-size:var(--text-xs); line-height:1.7 }
[role=alert] { color:var(--color-danger) }
.fields { grid-template-columns:repeat(auto-fit,minmax(min(15rem,100%),1fr)) }
label { gap:.4rem }
input:not([type=checkbox]) { font:inherit; padding:.65rem .75rem; background:var(--color-input); border:1px solid var(--color-border); color:var(--color-text); border-radius:var(--radius-sm); min-width:0 }
input[type=search] { flex:1 1 12rem }
input[type=checkbox] { accent-color:var(--color-accent); width:1rem; height:1rem }
footer { justify-content:flex-end }
</style>
