<script setup lang="ts">
import { computed, ref, onMounted } from 'vue'
import { fetchLinkStats, type Stats } from '../../api/links'
import PageState from '../PageState.vue'

const props = defineProps<{ code: string }>()
const data = ref<Stats>()
const error = ref('')
const sources: Record<string, string> = {
  wechat: '微信', qq: 'QQ', site: '站内', search: '搜索引擎', external: '其他网站', direct: '直接或未知',
}
const report = computed(() => {
  const totals = { visit:0, preview:0, limit:0, expired:0, disabled:0 }
  const referrals: Record<string, number> = {}
  const today = Date.parse(data.value?.today || '1970-01-01')
  const days = Array.from({ length:30 }, (_, index) => ({
    date: new Date(today - (29 - index) * 86400000).toISOString().slice(0, 10), visits: 0,
  }))
  for (const [date, event, source, count] of data.value?.rows ?? []) {
    totals[event] += count
    if (event !== 'visit') continue
    referrals[source] = (referrals[source] || 0) + count
    const day = days.find(d => d.date === date)
    if (day) day.visits += count
  }
  const peak = Math.max(1, ...days.map(d => d.visits))
  const last = days[29]!.visits
  const week = days.slice(-8,-1).reduce((sum, day) => sum + day.visits, 0) / 7
  return { days, peak, totals, referrals: Object.entries(referrals).sort((a,b) => b[1]-a[1]),
    spike: last >= 20 && last > week * 3, rejected: totals.limit + totals.expired + totals.disabled }
})
async function load() {
  error.value = ''
  try { data.value = await fetchLinkStats(props.code || undefined) }
  catch (err) { error.value = err instanceof Error ? err.message : '无法加载统计' }
}
onMounted(load)
</script>
<template>
  <PageState v-if="error" kind="error" :title="error" action-label="重试" @action="load" />
  <PageState v-else-if="!data" kind="loading" title="正在汇总访问" />
  <section v-else>
    <header>
      <h2>{{ code ? '/go/' + code : '全部短链' }}</h2>
      <RouterLink v-if="code" class="link" :to="{query:{tab:'stats'}}">查看全部</RouterLink>
      <small>近 30 天 · UTC</small>
    </header>
    <dl>
      <div><dt>有效访问</dt><dd>{{ report.totals.visit.toLocaleString() }}</dd></div>
      <div><dt>预览与预取</dt><dd>{{ report.totals.preview.toLocaleString() }}</dd></div>
      <div><dt>失效请求</dt><dd>{{ report.rejected.toLocaleString() }}</dd></div>
    </dl>
    <p v-if="report.spike" class="alert">今日访问至少 20 次，超过前 7 天日均的 3 倍。建议核对来源和短链投放情况。</p>
    <div v-if="report.rejected" class="alert">
      <strong>失效原因</strong>
      <span v-if="report.totals.limit">次数用尽 {{ report.totals.limit }}</span>
      <span v-if="report.totals.expired">已过期 {{ report.totals.expired }}</span>
      <span v-if="report.totals.disabled">已停用 {{ report.totals.disabled }}</span>
    </div>
    <h3>有效访问趋势</h3>
    <div class="chart">
      <div v-for="day in report.days" :key="day.date" :title="day.date + ' · ' + day.visits + ' 次'">
        <i :style="{height: (day.visits / report.peak * 100) + '%'}"></i>
      </div>
    </div>
    <footer><small>{{ report.days[0]!.date }}</small><small>峰值 {{ report.totals.visit ? report.peak : 0 }} 次</small><small>{{ data.today }}</small></footer>
    <details v-if="report.totals.visit"><summary>按日查看</summary>
      <div class="days"><small v-for="day in report.days" :key="day.date">{{ day.date.slice(5) }} · {{ day.visits }} 次</small></div>
    </details>
    <div class="columns">
      <div>
        <h3>有效访问来源</h3>
        <small>按客户端和来源站点估算，不保存来源网址。</small>
        <p v-for="[key, hits] in report.referrals" :key="key" class="line">
          {{ sources[key] || key }} <span>{{ hits }} 次 · {{ Math.round(100 * hits / report.totals.visit) }}%</span>
        </p>
        <p v-if="!report.referrals.length">暂无有效访问</p>
      </div>
      <div v-if="!code">
        <h3>短链明细</h3>
        <small>优先显示失效请求较多的短链，最多 20 条。</small>
        <RouterLink v-for="[key, hits, rejected] in data.top" :key="key" class="line link" :to="{query:{tab:'stats',code:key}}">
          /go/{{ key }} <span>{{ hits }} 次访问 · {{ rejected }} 次失效</span>
        </RouterLink>
        <p v-if="!data.top.length">暂无访问记录</p>
      </div>
    </div>
  </section>
</template>
<style scoped>
header,footer,.line { display:flex; align-items:center; gap:.65rem; flex-wrap:wrap; }
header small { margin-left:auto; }
h2,h3 { font-size:1.1rem; margin:0; overflow-wrap:anywhere; }
h3 { margin-block:1.3rem .7rem; font-size:1rem; }
small,dt,span,summary { color:var(--color-text-muted); font-size:var(--text-sm); }
dl,.columns,.days { display:grid; gap:1rem; grid-template-columns:repeat(auto-fit,minmax(min(7rem,100%),1fr)); }
dl { grid-template-columns:repeat(3,minmax(0,1fr)); gap:.4rem; padding:clamp(.7rem,3vw,1.2rem); overflow-wrap:anywhere; background:var(--color-surface); border-radius:var(--radius-md); }
dd { font-size:1.55rem; font-weight:600; margin:.5rem 0 0; font-variant-numeric:tabular-nums; }
.alert { display:flex; align-items:center; flex-wrap:wrap; padding:.8rem 1rem; gap:.6rem 1.1rem; color:var(--color-accent); line-height:1.65; }
.alert span { color:var(--color-text-secondary); }
@media(max-width:26rem) { dt { font-size:.8rem; } dd { font-size:1.35rem; } }
.chart { display:flex; gap:clamp(2px,.7vw,10px); height:9rem; margin-block:1rem .5rem; }
.chart div { flex:1; display:flex; align-items:end; border-radius:.25rem; background:var(--color-hover); }
.chart i { width:100%; border-radius:.25rem; background:linear-gradient(var(--color-accent),var(--color-accent-soft)); }
summary { cursor:pointer; padding-block:.85rem; }
.columns { grid-template-columns:repeat(auto-fit,minmax(min(19rem,100%),1fr)); gap:2rem; }
footer,.line { justify-content:space-between; }
.line { min-height:44px; padding-block:.65rem; border-bottom:1px solid var(--color-border-soft); overflow-wrap:anywhere; margin:0; }
</style>
