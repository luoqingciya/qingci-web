<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'

import { fetchPublicPortal, type PortalItem } from '../../api/platform'
import SiteFooter from '../../components/SiteFooter.vue'
import SiteHeader from '../../components/SiteHeader.vue'
import { useSiteStore } from '../../stores/site'
import { setPageMeta } from '../../composables/usePageMeta'

const site = useSiteStore()
const items = ref<PortalItem[]>([])
const authenticated = ref(false)
const loading = ref(true)
const selectedCategory = ref('全部')
const keyword = ref('')

const categories = computed(() => {
  const set = new Set<string>(['全部'])
  for (const it of items.value) set.add(it.category || '常用服务')
  return Array.from(set)
})

const filtered = computed(() => {
  const kw = keyword.value.trim().toLowerCase()
  return items.value.filter((it) => {
    if (selectedCategory.value !== '全部' && it.category !== selectedCategory.value) return false
    if (!kw) return true
    return (
      it.name.toLowerCase().includes(kw) ||
      it.description.toLowerCase().includes(kw) ||
      it.url.toLowerCase().includes(kw)
    )
  })
})

function statusClass(status: string): string {
  if (status === 'up') return 'is-up'
  if (status === 'down') return 'is-down'
  return 'is-unknown'
}

onMounted(async () => {
  setPageMeta({ title: '服务导航' })
  void site.load()
  try {
    const res = await fetchPublicPortal()
    items.value = res.items
    authenticated.value = res.authenticated
  } catch {
    items.value = []
  } finally {
    loading.value = false
  }
})
</script>

<template>
  <div class="portal-page">
    <SiteHeader area="home" />
    <main class="portal-main">
      <header class="portal-head">
        <div>
          <h1 class="portal-title">个人服务导航</h1>
          <p class="portal-sub">
            {{ authenticated ? '已登录管理员会话：已展示公开与私有服务入口及实时状态。' : '精选公开项目、自建服务与实用站点入口。' }}
          </p>
        </div>
        <input
          v-model="keyword"
          class="portal-search"
          type="search"
          placeholder="搜索服务或域名…"
          aria-label="搜索服务"
        />
      </header>

      <div v-if="categories.length > 2" class="portal-cats" role="tablist" aria-label="服务分类">
        <button
          v-for="cat in categories"
          :key="cat"
          class="cat-chip"
          :class="{ 'is-active': selectedCategory === cat }"
          type="button"
          @click="selectedCategory = cat"
        >
          {{ cat }}
        </button>
      </div>

      <p v-if="loading" class="portal-empty">正在加载服务导航…</p>
      <p v-else-if="!filtered.length" class="portal-empty">
        暂无匹配的服务卡片。{{ authenticated ? '可前往后台「导航门户」添加或一键同步静态站点与反代服务。' : '' }}
      </p>

      <section v-else class="portal-grid">
        <a
          v-for="item in filtered"
          :key="item.id"
          class="portal-card"
          :href="item.url"
          :target="item.open_in_new_tab ? '_blank' : undefined"
          :rel="item.open_in_new_tab ? 'noopener noreferrer' : undefined"
        >
          <div class="portal-card__top">
            <span class="portal-card__badge">{{ item.category }}</span>
            <div class="portal-card__meta">
              <span v-if="item.visibility === 'admin'" class="priv-tag">私有</span>
              <span
                v-if="item.health_check_url"
                class="health-dot"
                :class="statusClass(item.health_status)"
                :title="item.health_status === 'up' ? `在线 ${item.health_latency_ms ?? ''}ms` : item.health_status === 'down' ? '不可达' : '未探测'"
              />
            </div>
          </div>
          <h2 class="portal-card__name">{{ item.name }}</h2>
          <p class="portal-card__desc">{{ item.description || item.url }}</p>
          <span class="portal-card__foot">
            <span class="portal-card__url">{{ item.url }}</span>
            <span v-if="item.health_status === 'up' && item.health_latency_ms !== null" class="latency">
              {{ item.health_latency_ms }}ms
            </span>
          </span>
        </a>
      </section>
    </main>
    <SiteFooter :config="site.config" />
  </div>
</template>

<style scoped>
.portal-page {
  display: flex;
  flex-direction: column;
  min-height: 100vh;
}
.portal-main {
  flex: 1;
  width: 100%;
  max-width: var(--content-max);
  margin: 0 auto;
  padding: 2rem 1rem 3.5rem;
}
.portal-head {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-end;
  justify-content: space-between;
  gap: 1rem;
  margin-bottom: 1.5rem;
}
.portal-title {
  margin: 0;
  font-size: clamp(1.75rem, 4vw, 2.35rem);
  font-weight: 700;
  letter-spacing: -0.02em;
}
.portal-sub {
  margin: 0.4rem 0 0;
  color: var(--color-text-muted);
  font-size: var(--text-sm);
}
.portal-search {
  width: min(18rem, 100%);
  padding: 0.55rem 0.85rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-pill);
  background: var(--color-input);
  color: var(--color-text);
  font-size: var(--text-sm);
}
.portal-cats {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
  margin-bottom: 1.5rem;
}
.cat-chip {
  padding: 0.36rem 0.85rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-pill);
  background: var(--color-surface);
  color: var(--color-text-muted);
  font-size: var(--text-xs);
  cursor: pointer;
}
.cat-chip.is-active {
  border-color: var(--color-accent-border);
  background: var(--color-accent-soft);
  color: var(--color-accent);
}
.portal-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(16.5rem, 1fr));
  gap: 1rem;
}
.portal-card {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
  padding: 1.15rem 1.2rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  background: var(--color-surface);
  transition: transform 0.18s ease, border-color 0.18s ease, background 0.18s ease;
}
.portal-card:hover {
  transform: translateY(-2px);
  border-color: var(--color-accent-border);
  background: var(--color-surface-soft);
}
.portal-card__top {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 0.5rem;
}
.portal-card__badge {
  font-size: 0.72rem;
  color: var(--color-text-dim);
}
.portal-card__meta {
  display: inline-flex;
  align-items: center;
  gap: 0.45rem;
}
.priv-tag {
  padding: 0.1rem 0.45rem;
  border-radius: var(--radius-pill);
  background: var(--color-warn-bg);
  color: var(--color-warn);
  font-size: 0.68rem;
}
.health-dot {
  width: 0.55rem;
  height: 0.55rem;
  border-radius: 999px;
}
.health-dot.is-up { background: var(--color-ok); box-shadow: 0 0 8px var(--color-ok); }
.health-dot.is-down { background: var(--color-danger); }
.health-dot.is-unknown { background: var(--color-text-dim); opacity: 0.45; }
.portal-card__name {
  margin: 0.1rem 0 0;
  font-size: var(--text-lg);
  font-weight: 600;
  color: var(--color-text);
}
.portal-card__desc {
  margin: 0;
  flex: 1;
  font-size: var(--text-xs);
  color: var(--color-text-muted);
  line-height: 1.5;
}
.portal-card__foot {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 0.5rem;
  margin-top: 0.25rem;
  font-size: 0.72rem;
  color: var(--color-text-dim);
}
.portal-card__url {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.latency {
  color: var(--color-ok);
  font-variant-numeric: tabular-nums;
}
.portal-empty {
  padding: 3rem 1rem;
  text-align: center;
  color: var(--color-text-muted);
}
</style>
