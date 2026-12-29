<script setup lang="ts">
import { Compass, ArrowUpRight } from '@lucide/vue'
import { computed, onMounted, ref } from 'vue'
import { fetchPublicPortal, type PortalItem } from '../api/platform'
import { useSiteStore } from '../stores/site'
import { portalHref } from '../utils/nav'
import { directoryItems } from '../utils/portal'
import PageState from './PageState.vue'

const props = defineProps<{ compact?: boolean }>()
const site = useSiteStore()
const services = ref<PortalItem[]>([])
const items = computed(() => directoryItems(services.value, site.modulesReady && site.modules.enable_tools, window.location.origin)
  .flatMap(item => {
    const href = portalHref(item.url)
    return href ? [{ ...item, href }] : []
  }))
const authenticated = ref(false)
const loading = ref(true)
const failed = ref(false)
const category = ref('')
const keyword = ref('')
const searchInput = ref<HTMLInputElement>()

const categories = computed(() => [...new Set(items.value.map(item => item.category))])
const visible = computed(() => {
  const term = keyword.value.trim().toLowerCase()
  // 首页默认展示前八项，输入后检索所有有权查看的服务。
  if (props.compact && !term) return items.value.slice(0, 8)
  return items.value.filter(item =>
    (!category.value || item.category === category.value) &&
    [item.name, item.description, item.url, item.category].some(value => value.toLowerCase().includes(term))
  )
})

function reset() {
  keyword.value = ''
  category.value = ''
  searchInput.value?.focus()
}

async function load() {
  loading.value = true
  failed.value = false
  try {
    const result = await fetchPublicPortal()
    services.value = result.items.map(item => ({ ...item, category: item.category || '常用服务' }))
    authenticated.value = result.authenticated
  } catch {
    failed.value = true
  } finally {
    loading.value = false
  }
}

onMounted(load)
</script>

<template>
  <div class="directory" :class="{ compact }">
    <header class="directory-head">
      <h2 v-if="compact">服务导航</h2>
      <div v-else>
        <h1>个人服务导航</h1>
        <p>{{ authenticated ? '已登录，可查看公开和私有服务。' : '精选公开项目、自建服务与实用站点入口。' }}</p>
      </div>
      <input v-if="items.length" ref="searchInput" v-model="keyword" type="search"
        class="portal-search" placeholder="搜索服务或域名…" aria-label="搜索服务" />
      <RouterLink v-if="compact" to="/portal">全部服务 →</RouterLink>
    </header>

    <div v-if="!compact && categories.length > 1" class="categories" role="group" aria-label="服务分类">
      <button v-for="cat in ['', ...categories]" :key="cat" type="button"
        :aria-pressed="category === cat" @click="category = cat">{{ cat || '全部' }}</button>
    </div>
    <PageState v-if="loading" kind="loading" title="正在加载服务导航" />
    <PageState v-else-if="failed" kind="error" title="服务导航加载失败"
      description="暂时无法获取服务列表，请稍后重试。" action-label="重试" @action="load" />
    <PageState v-else-if="!items.length" kind="empty" :icon="Compass" title="暂时没有可用服务"
      :description="authenticated ? '可在后台的「导航门户」添加服务。' : '公开的服务入口会显示在这里。'" />
    <PageState v-else-if="!visible.length" kind="empty" :icon="Compass" title="没有匹配的服务"
      description="试试其他关键词，或清除筛选条件。" action-label="清除筛选" @action="reset" />
    <section v-if="!loading && visible.length" class="portal-grid" aria-label="服务列表">
      <a v-for="(item,i) in visible" :key="item.id" class="portal-card" :style="{ '--row': i }" :href="item.href"
        :target="item.open_in_new_tab ? '_blank' : undefined"
        :rel="item.open_in_new_tab ? 'noopener noreferrer' : undefined">
        <div class="card-meta">
          <span class="category">{{ item.category }}</span>
          <span v-if="item.visibility === 'admin'" class="private">私有</span>
          <span v-if="item.health_check_url" class="health" :data-status="item.health_status">
            {{ item.health_status === 'down' ? '不可达' : item.health_status === 'up' ? '在线' : '未探测' }}
          </span>
        </div>
        <h3>{{ item.name }} <ArrowUpRight :size="16" aria-hidden="true" /></h3>
        <p :title="item.description || item.url">{{ item.description || item.url }}</p>
        <div v-if="!compact" class="card-foot">
          <span>{{ item.url }}</span>
          <span v-if="item.health_status === 'up' && item.health_latency_ms != null">{{ item.health_latency_ms }}ms</span>
        </div>
      </a>
    </section>
  </div>
</template>

<style scoped>
.directory-head, .categories, .card-meta, .card-foot {
  display: flex;
  align-items: center;
  gap: .5rem;
}
.directory-head, .categories { flex-wrap: wrap; margin-bottom: 1.35rem; }
.directory-head { gap: 1rem; justify-content: space-between; }
h1, h2, h3, p { margin: 0; }
h1 { font-size: clamp(1.75rem, 4vw, 2.35rem); letter-spacing: -.02em; }
h2 { font-size: var(--text-xl); font-weight: 600; }
.directory-head p, .directory-head a { color: var(--color-text-muted); font-size: var(--text-sm); }
.directory-head p { margin-top: .4rem; }
.directory-head a:hover { color: var(--color-accent); }
.portal-search {
  width: min(18rem, 100%);
  min-height: 2.6rem;
  padding: .45rem .9rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-pill);
  background: var(--color-input);
  color: var(--color-text);
  font: inherit;
  font-size: var(--text-sm);
}
.compact .portal-search { margin-left: auto; }
.categories button {
  padding: .4rem .9rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-pill);
  background: var(--color-surface);
  color: var(--color-text-muted);
  font-size: var(--text-sm);
  cursor: pointer;
}
.categories button[aria-pressed=true] {
  border-color: var(--color-accent-border);
  background: var(--color-accent-soft);
  color: var(--color-accent);
}
.portal-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 16rem), 1fr));
  gap: 1rem;
}
.portal-card {
  display: flex;
  flex-direction: column;
  min-width: 0;
  gap: .45rem;
  padding: 1.15rem 1.2rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  background: var(--color-surface);
  overflow-wrap: anywhere;
  transition: transform .18s ease, border-color .18s ease, background .18s ease;
}
.compact .portal-card {
  padding: .9rem 1.1rem;
  border-color: transparent;
  border-radius: var(--radius-md);
  background: var(--color-sheen);
}
.directory .portal-card:is(:hover, :focus-visible) {
  transform: translateY(-2px);
  border-color: var(--color-accent-border);
  background: var(--color-surface-soft);
}
h3 { font-size: var(--text-lg); line-height: 1.4; }
.portal-card p {
  margin-bottom: auto;
  color: var(--color-text-muted);
  font-size: var(--text-sm);
  line-height: 1.5;
}
.compact .portal-card p {
  display: -webkit-box;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
  overflow: hidden;
}
.card-meta, .card-foot { font-size: .73rem; color: var(--color-text-dim); }
.card-foot { justify-content: space-between; }
.card-foot span:first-child, .category { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.private, .health, .card-foot span + span { flex: none; white-space: nowrap; }
.private { color: var(--color-warn); }
.health { margin-left: auto; }
.health[data-status=up] { color: var(--color-ok); }
.health[data-status=down] { color: var(--color-danger); }
.health::before {
  content: '';
  display: inline-block;
  vertical-align: .1em;
  width: .45rem;
  height: .45rem;
  margin-right: .3rem;
  border-radius: 50%;
  background: currentColor;
}
@media (min-width: 73rem) {
  .portal-grid:has(> :nth-child(6):last-child) { grid-template-columns: repeat(3, minmax(0, 1fr)); }
}
@media (max-width: 40rem) {
  .directory-head { gap: .75rem; margin-bottom: .95rem; }
  .portal-search { order: 1; width: 100%; font-size: 1rem; }
  .portal-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); gap: .65rem; }
  .portal-card, .compact .portal-card { padding: .8rem .7rem; gap: .3rem; }
  .portal-card:only-child { grid-column: 1 / -1; }
  .portal-card p { font-size: var(--text-xs); }
  h3 { font-size: 1rem; }
  .card-meta { gap: .3rem; }
  .compact .portal-card {
    display: grid;
    grid-template-columns: 1fr auto;
    align-content: start;
    align-items: center;
  }
  .compact .category { display: none; }
  .compact h3 { grid-area: 1 / 1; }
  .compact .card-meta { grid-area: 1 / 2; flex-wrap: wrap; justify-content: end; }
  .compact .portal-card p { grid-column: 1 / -1; }
  .compact .health { font-size: 0; }
  .compact .health::before { font-size: .75rem; margin: 0; }
  .compact .health[data-status=down] { font-size: .7rem; }
  .compact .health[data-status=down]::before { display: none; }
  .card-foot { font-size: .7rem; }
  .categories button { min-height: 2.6rem; }
}

h3 { display:flex; align-items:center; justify-content:space-between; gap:.4rem; }
h3 svg { flex:none; color:var(--color-accent); }
.portal-card { background:var(--color-canvas); box-shadow:var(--shadow-card); }
.portal-card .category { color:var(--color-accent); }
.portal-search:focus-visible { border-color:var(--color-accent); box-shadow:0 0 0 .2rem var(--color-accent-soft); }
@media(prefers-reduced-motion:no-preference) {
  .portal-card svg { transition:transform .25s var(--ease-out); }
  .portal-card:is(:hover,:focus-visible) svg { transform:translate(2px,-2px); }
}

</style>
