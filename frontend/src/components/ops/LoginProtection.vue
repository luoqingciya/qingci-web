<script setup lang="ts">
import { computed, onActivated, onDeactivated, ref, shallowRef } from 'vue'
import { ShieldCheck, RefreshCw } from '@lucide/vue'
import { banIpAddress, fetchProtection, releaseBan, saveProtection, type IpBan, type LoginPolicy } from '../../api/ops'
import { useDialog } from '../../composables/useDialog'
import { useToast } from '../../composables/useToast'
import { useVisiblePolling } from '../../composables/useVisiblePolling'
import { formatDateTime } from '../../utils/format'

const dialog = useDialog()
const toast = useToast()
const defaults: LoginPolicy = { requests_per_minute: 20, burst: 10, failure_limit: 5, window_minutes: 10, ban_minutes: 15 }
const groups = [
  { title: '登录限流', hint: '密码、二次验证和 Passkey 共用每个 IP 的额度。超出后返回 429，额度随时间恢复。', fields: [
    ['requests_per_minute', '每分钟请求数', 2, 120], ['burst', '额外突发请求', 2, 30],
  ] },
  { title: '自动封禁', hint: '累计密码、动态码和恢复码错误。达到阈值后暂停该 IP 的密码登录，仍可使用 Passkey。', fields: [
    ['window_minutes', '统计窗口（分钟）', 1, 1440], ['failure_limit', '失败次数', 2, 30], ['ban_minutes', '封禁时长（分钟）', 1, 10080],
  ] },
] as const
const rules = ref({...defaults})
const saved = ref<LoginPolicy>()
const dirty = computed(() => saved.value && groups.some(g => g.fields.some(([k]) => rules.value[k] !== saved.value?.[k])))
const bans = shallowRef<IpBan[]>([])
const filter = ref('')
const manual = ref(false)
const ip = ref('')
const reason = ref('')
const reload = ref(false)
const error = ref('')
const busy = ref(false)
const pending = ref(false)
const now = ref(Date.now())
const received = ref(now.value)
const elapsed = computed(() => Math.max(0, Math.floor((now.value - received.value) / 1000)))
const active = computed(() => bans.value.filter(b => b.remaining === null || b.remaining > elapsed.value))
const rows = computed(() => {
  const keyword = filter.value.trim().toLowerCase()
  return keyword ? active.value.filter(b => (b.ip + ' ' + b.reason).toLowerCase().includes(keyword)) : active.value
})
function duration(seconds: number) {
  return [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60, seconds % 60].map(n => String(n).padStart(2,'0')).join(':')
}
let request = 0
async function load() {
  const id = ++request
  pending.value = true
  try {
    const data = await fetchProtection()
    if (id !== request) return
    if (!dirty.value) rules.value = {...data.rules}
    saved.value = data.rules
    bans.value = data.bans
    reload.value = data.reload_enabled
    received.value = now.value = Date.now()
    error.value = ''
  } catch (e) {
    if (id === request) error.value = e instanceof Error ? e.message : '刷新失败'
  } finally {
    if (id === request) pending.value = false
  }
}
async function change(mode: 'rules' | 'add' | 'remove', ban?: IpBan) {
  if (busy.value) return
  if (mode !== 'rules' && !await dialog.confirm({
    title: ban ? '解除封禁' : '加入 Nginx 黑名单',
    message: ban ? '确认解除 ' + ban.ip + ' 的' + (ban.kind === 'auto' ? '密码登录限制？账号锁定和限流仍独立生效。' : ' Nginx 封禁？') :
      '将永久拦截 ' + ip.value + ' 的站点访问。网段会覆盖其中的所有 IP。',
    tone: 'danger', confirmText: ban ? '确认解封' : '确认封禁',
  })) return
  busy.value = true
  ++request
  try {
    if (mode === 'rules') {
      saved.value = await saveProtection({...rules.value})
      toast.success('登录保护规则已生效')
    } else if (ban) {
      await releaseBan(ban)
      toast.success(ban.kind === 'manual' && !reload.value ? '已移除，需手动重载 Nginx' : '已解除封禁')
    } else {
      const result = await banIpAddress(ip.value, reason.value)
      toast.success(result.already_banned ? '已在黑名单中' : reload.value ? '已加入黑名单' : '已保存，需手动重载 Nginx')
      ip.value = reason.value = ''
      manual.value = false
    }
  } catch (e) {
    toast.error(e instanceof Error ? e.message : '操作失败')
  } finally {
    await load()
    busy.value = false
  }
}
const selected = ref(false)
const countdown = computed(() => selected.value && active.value.some(b => b.remaining !== null))
onActivated(() => { selected.value = true })
onDeactivated(() => { selected.value = false })
useVisiblePolling(countdown, 1000, () => { now.value = Date.now() })
useVisiblePolling(selected, 15000, () => {
  if (!busy.value && !pending.value) void load()
})
</script>

<template>
  <section class="protection">
    <p v-if="error" role="alert">{{ error }} · 列表可能已过期</p>
    <div class="panel">
      <header>
        <h2><ShieldCheck :size="19" /> IP 封禁 <small>{{ active.length }}</small></h2>
        <button class="button button--sm" :disabled="pending || busy" @click="load"><RefreshCw :size="14" /> 刷新</button>
        <button class="button button--sm" :disabled="!saved || busy" :aria-expanded="manual" @click="manual = !manual">{{ manual ? '取消' : '手动封禁' }}</button>
      </header>
      <form v-if="manual" class="row" @submit.prevent="change('add')">
        <input v-model.trim="ip" aria-label="IP 或网段" placeholder="IPv4、IPv6 或 CIDR 网段" required maxlength="64" />
        <input v-model.trim="reason" aria-label="封禁原因" placeholder="封禁原因" maxlength="120" required />
        <button class="button button--sm" :disabled="busy">永久封禁</button>
      </form>
      <p v-if="saved && !reload">当前未配置自动重载。手动黑名单修改后需重载 Nginx 才能生效。</p>
      <input v-if="active.length || filter" v-model="filter" type="search" placeholder="搜索 IP 或原因" aria-label="搜索 IP 或原因" />
      <p v-if="!rows.length" class="empty">{{ !saved ? (error ? '暂时无法读取' : '正在读取…') : active.length ? '无匹配记录' : '当前没有封禁的 IP' }}</p>
      <article v-for="b in rows" :key="b.kind + b.ip">
        <div><code>{{ b.ip }}</code><small>{{ b.kind === 'auto' ? '自动 · 密码登录' : '手动 · Nginx' }}</small></div>
        <div>{{ b.reason }}<small>{{ b.blocked_at ? formatDateTime(b.blocked_at) + ' 封禁' : '未记录开始时间' }}</small></div>
        <div><strong>{{ b.remaining === null ? '永久' : '剩余 ' + duration(b.remaining - elapsed) }}</strong><small v-if="b.until">{{ formatDateTime(b.until) }} 到期</small></div>
        <button class="button button--sm" :disabled="busy" @click="change('remove', b)">解封</button>
      </article>
    </div>
    <form v-if="saved" class="panel" @submit.prevent="change('rules')">
      <section v-for="g in groups" :key="g.title">
        <h2>{{ g.title }}</h2><p>{{ g.hint }}</p>
        <div class="fields">
          <label v-for="[k,label,min,max] in g.fields" :key="k">{{ label }}
            <input v-model.number="rules[k]" type="number" :min="min" :max="max" required :disabled="busy" />
            <small>{{ min }} – {{ max }}</small>
          </label>
        </div>
      </section>
      <p>修改统计窗口或失败次数会清空未封禁计数。已封禁的 IP 保留原到期时间。账号连续失败 5 次后的等待时间独立计算。</p>
      <footer>
        <button type="button" class="button button--sm" :disabled="busy" @click="rules = {...defaults}">填入默认值</button>
        <button class="button button--sm button--primary" :disabled="!dirty || busy">保存规则</button>
      </footer>
    </form>
  </section>
</template>
<style scoped>
.protection,.panel, label { display:grid; gap:1rem; min-width:0; grid-template-columns:minmax(0,1fr) }
.panel { padding:clamp(1rem,2vw,1.5rem); background:var(--color-surface); border:1px solid var(--color-border-soft); border-radius:var(--radius-md); font-size:var(--text-sm) }
h2,header,footer,.row {display:flex;gap:.55rem;align-items:center;flex-wrap:wrap}
h2 {font-size:1rem;margin:0 auto 0 0}
footer {justify-content:flex-end}
small,p {display:block;color:var(--color-text-muted);font-size:var(--text-xs);margin:0;line-height:1.75}
h2+p {margin:.4rem 0 .9rem}
.empty {text-align:center;padding:1rem 0}
.fields {display:grid;grid-template-columns:repeat(auto-fit,minmax(min(11rem,100%),1fr));gap:1rem}
label {gap:.35rem}
input {width:100%;min-width:0;border-radius:var(--radius-sm);border:1px solid var(--color-border);background:var(--color-input);color:var(--color-text);padding:.65rem .8rem;font:inherit}
.row input {flex:1 1 12rem}
article,form.panel section + section {border-top:1px solid var(--color-border-soft);padding-top:1rem}
article {display:grid;grid-template-columns:1fr 1.5fr 1.2fr auto;gap:.8rem;align-items:center;overflow-wrap:anywhere}
strong {color:var(--color-accent);font-variant-numeric:tabular-nums}
@media(max-width:850px){article{grid-template-columns:1fr auto} article div:nth-child(-n+2){grid-column:1/-1}}
</style>
