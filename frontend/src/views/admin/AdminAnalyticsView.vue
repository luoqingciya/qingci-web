<script setup lang="ts">
import { computed, onMounted, ref, shallowRef, watch } from 'vue'
import { RefreshCw } from '@lucide/vue'
import { fetchStats, type ViewStats } from '../../api/engagement'
import AdminTabBar from '../../components/AdminTabBar.vue'
import ContentPage from '../../components/ContentPage.vue'
import PageHeader from '../../components/PageHeader.vue'
import PageState from '../../components/PageState.vue'
import { readChartTheme, useChart, type ChartOption } from '../../composables/useEcharts'
import { setPageMeta } from '../../composables/usePageMeta'
import { areaUrl } from '../../utils/nav'

const labels: Record<string,string> = {
  home:'首页', about:'关于', portal:'服务导航', cube:'魔方复原', blog:'文章列表',
  'blog-post':'文章详情', 'blog-archive':'归档', 'blog-search':'文章搜索', share:'生活动态',
}
const format = new Intl.NumberFormat('zh-CN').format
const range = ref(7)
const refresh = ref(0)
const data = shallowRef<ViewStats>()
const error = ref(false)
const chart = ref<HTMLElement | null>(null)
watch([range, refresh], async ([days], _, onCleanup) => {
  const request = new AbortController()
  onCleanup(() => request.abort())
  error.value = false
  data.value = undefined
  try {
    const response = await fetchStats(days, request.signal)
    if (!request.signal.aborted) data.value = response
  } catch { if (!request.signal.aborted) error.value = true }
}, { immediate:true })
onMounted(() => setPageMeta({ title:'浏览统计' }))

const days = computed(() => data.value?.days ?? [])
const views = computed(() => days.value.reduce((sum, row) => sum + row.views, 0))
const cards = computed(() => [
  { label:'今日浏览', value: days.value.at(-1)?.views ?? 0 },
  { label:'今日独立 IP', value: days.value.at(-1)?.visitors ?? 0 },
  { label:'近 ' + range.value + ' 天浏览', value: views.value },
  { label:'同期文章阅读', value: days.value.reduce((sum,row) => sum + row.articles, 0) },
])
const option = computed<ChartOption>(() => {
  const theme = readChartTheme()
  return {
    animation: false,
    tooltip: { trigger:'axis', confine:true, renderMode:'richText', backgroundColor:theme.surface, textStyle:{ color:theme.text } },
    grid: { left:12, right:18, top:18, bottom:15, containLabel:true },
    xAxis: { type:'category', data:days.value.map(d => d.date.slice(5).replace('-', '/')), axisLabel:{ color:theme.muted, hideOverlap:true }, axisLine:{ lineStyle:{color:theme.border} } },
    yAxis: { type:'value', minInterval:1, axisLabel:{ color:theme.muted }, splitLine:{ lineStyle:{color:theme.border} } },
    series: [
      { name:'浏览量', type:'bar', barMaxWidth:34, itemStyle:{color:theme.accent,borderRadius:[5,5,0,0]}, data:days.value.map(d => d.views) },
      { name:'独立 IP', type:'line', symbolSize:7, color:theme.ok, data:days.value.map(d => d.visitors) },
    ],
  }
})
useChart(chart, option)
</script>

<template>
  <ContentPage area="admin">
    <PageHeader title="浏览统计">
      <button type="button" class="button button--sm" :disabled="!data && !error" @click="refresh++"><RefreshCw :size="15" />刷新</button>
    </PageHeader>
    <AdminTabBar role="group" aria-label="统计周期">
      <button v-for="count in [7,30]" :key="count" class="form-tab" :aria-pressed="range === count" @click="range = count">近 {{ count }} 天</button>
    </AdminTabBar>
    <PageState v-if="error" kind="error" title="浏览统计加载失败" action-label="重试" @action="refresh++" />
    <PageState v-else-if="!data" kind="loading" title="正在加载浏览统计" />
    <template v-else>
      <dl class="metrics">
        <div v-for="card in cards" :key="card.label"><dt>{{ card.label }}</dt><dd>{{ format(card.value) }}</dd></div>
      </dl>
      <section class="trend">
        <header><h2>浏览趋势</h2><span>浏览量</span><span>独立 IP</span></header>
        <div v-if="views" ref="chart" class="graph" aria-hidden="true" />
        <p v-else>尚无浏览记录。访客打开前台页面后，这里会显示趋势。</p>
        <details>
          <summary>按日明细</summary>
          <table>
            <thead><tr><th>日期</th><th>浏览量</th><th>独立 IP</th><th>文章阅读</th></tr></thead>
            <tbody><tr v-for="d in days" :key="d.date"><td>{{ d.date.slice(5) }}</td><td>{{ d.views }}</td><td>{{ d.visitors }}</td><td>{{ d.articles }}</td></tr></tbody>
          </table>
        </details>
      </section>
      <div class="rankings">
        <section>
          <h2>页面分布</h2>
          <p v-if="!data.pages.length">暂无记录</p>
          <div v-for="row in data.pages" :key="row.page" class="bar">
            <span>{{ labels[row.page] ?? row.page }}</span><b>{{ format(row.views) }}</b>
            <div><i :style="{ width: (row.views / views * 100) + '%' }" /></div>
          </div>
        </section>
        <section>
          <h2>热门文章</h2>
          <p v-if="!data.posts.length">暂无已发布文章的阅读记录</p>
          <ol>
            <li v-for="post in data.posts" :key="post.id">
              <a :href="areaUrl('blog', '/' + encodeURIComponent(post.slug))" target="_blank" rel="noopener">{{ post.title }}</a>
              <b>{{ format(post.views) }}</b>
            </li>
          </ol>
        </section>
      </div>
      <p>按北京时间统计近 30 天的前台页面浏览，文章详情按成功读取次数计。独立 IP 每天去重，共享网络的访客可能合并计数。后台、考试和私密链接不计入。</p>
    </template>
  </ContentPage>
</template>

<style scoped>
.metrics, .rankings { display:grid; grid-template-columns:repeat(2,minmax(0,1fr)); gap:1rem; margin:0; }
.metrics { grid-template-columns:repeat(4,minmax(0,1fr)); }
.metrics > div, section { background:var(--color-surface); border:1px solid var(--color-border-soft); border-radius:var(--radius-lg); padding:clamp(1rem,2vw,1.45rem); min-width:0; }
dt, p, summary, header span { color:var(--color-text-muted); font-size:var(--text-sm); line-height:1.7; }
dd, b, table { font-variant-numeric:tabular-nums; }
dd { margin:.5rem 0 0; font-size:clamp(1.35rem,3vw,2rem); overflow-wrap:anywhere; font-weight:600; color:var(--color-accent); }
.trend { margin:1rem 0; }
header,.bar, li { display:flex; flex-wrap:wrap; align-items:center; gap:.65rem; }
h2 { font-size:1.05rem; margin:0 auto 0 0; }
header span::before { content:''; display:inline-block; background:var(--color-accent); width:.55rem; height:.55rem; margin-right:.35rem; border-radius:2px; }
header span:last-child::before { border-radius:50%; background:var(--color-ok); }
.graph { height:clamp(14rem,31vh,21rem); margin-top:.8rem; }
summary { padding:.65rem 0; cursor:pointer; }
table { width:100%; font-size:var(--text-sm); text-align:right; }
th:first-child,td:first-child { text-align:left; }
td, th { padding:.55rem 0; border-bottom:1px solid var(--color-border-soft); }
.bar, li { font-size:var(--text-sm); margin-top:1rem; }
b { margin-left:auto; }
.bar div { width:100%; background:var(--color-hover); height:.32rem; border-radius:.32rem; }
i { background:var(--color-accent); display:block; height:100%; border-radius:inherit; }
ol { padding:0; counter-reset:rank; }
li { flex-wrap:nowrap; }
li::before { counter-increment:rank; content:counter(rank,decimal-leading-zero); color:var(--color-text-dim); }
li a { overflow-wrap:anywhere; }
@media(max-width:44rem) {
  .metrics { grid-template-columns:repeat(2,minmax(0,1fr)); gap:.6rem; }
  .rankings { grid-template-columns:1fr; }
}
</style>
