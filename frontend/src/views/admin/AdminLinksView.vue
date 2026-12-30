<script setup lang="ts">
import { setPageMeta } from '../../composables/usePageMeta'
import { computed, defineAsyncComponent, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ChartNoAxesCombined, History, Link2, Route, ScanSearch, Image } from '@lucide/vue'
import AdminTabBar from '../../components/AdminTabBar.vue'
import ContentPage from '../../components/ContentPage.vue'
import PageHeader from '../../components/PageHeader.vue'
import RedirectRules from '../../components/RedirectRules.vue'
import ShortLinks from '../../components/links/ShortLinks.vue'

const LinkStats = defineAsyncComponent(() => import('../../components/links/LinkStats.vue'))
const LinkCheck = defineAsyncComponent(() => import('../../components/links/LinkCheck.vue'))
const LinkHistory = defineAsyncComponent(() => import('../../components/links/LinkHistory.vue'))
const SharingSettings = defineAsyncComponent(() => import('../../components/links/SharingSettings.vue'))
const tabs = [
  ['links', '短链接', Link2], ['stats', '访问分析', ChartNoAxesCombined],
  ['redirects', '重定向', Route], ['history', '历史网址', History],
  ['check', '链接检查', ScanSearch], ['sharing', '分享卡片', Image],
] as const
onMounted(() => setPageMeta({ title:'链接中心' }))
const route = useRoute()
const router = useRouter()
const domain = computed(() => String(route.query.domain || ''))
const tab = computed(() => tabs.find(([id]) => route.query.tab === id)?.[0] || 'links')
const rules = ref<InstanceType<typeof RedirectRules>>()
</script>

<template>
  <ContentPage area="admin">
    <PageHeader title="链接中心">
      <div v-if="tab === 'redirects'" class="actions">
        <button class="button" :disabled="rules?.busy" @click="rules?.load()">刷新</button>
        <button class="button button--primary" :disabled="rules?.busy || !!rules?.error" @click="rules?.open()">新增重定向</button>
      </div>
    </PageHeader>
    <AdminTabBar class="link-tabs" role="group" aria-label="链接管理">
      <button v-for="[id, label, icon] in tabs" :key="id" class="form-tab" :aria-pressed="tab === id"
        @click="router.replace({ query: { tab: id } })">
        <component :is="icon" :size="16" aria-hidden="true" />{{ label }}
      </button>
    </AdminTabBar>
    <ShortLinks v-if="tab === 'links'" />
    <LinkStats v-else-if="tab === 'stats'" :key="String(route.query.code || '')" :code="String(route.query.code || '')" />
    <template v-else-if="tab === 'redirects'">
      <p v-if="domain">{{ domain }} · <RouterLink class="link" :to="{query:{tab}}">清除筛选</RouterLink></p>
      <RedirectRules ref="rules" :domain="domain" />
    </template>
    <LinkHistory v-else-if="tab === 'history'" />
    <LinkCheck v-else-if="tab === 'check'" />
    <SharingSettings v-else />
  </ContentPage>
</template>

<style scoped>
.actions { display:flex; gap:.5rem; flex-wrap:wrap; }
.link-tabs { margin-block: 1rem 1.5rem; display: flex; gap:.25rem; flex-wrap:wrap; }
.link-tabs .form-tab { min-height:44px; justify-content:center; }
@media(max-width:48rem) {
  .form-tabs.link-tabs { display:grid; grid-template-columns:repeat(3,minmax(0,1fr)); }
  .link-tabs .form-tab { font-size:.82rem; padding:.25rem; }
}
@media(max-width:24rem) { .link-tabs .form-tab svg { display:none; } }
</style>
