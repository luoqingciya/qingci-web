<script setup lang="ts">
import { computed, defineAsyncComponent, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'

import AppBackground from './components/AppBackground.vue'
import PageState from './components/PageState.vue'
import { beginPage, refreshPageMeta, setPageMeta, updateBrand } from './composables/usePageMeta'
import { useToast } from './composables/useToast'
import { homeUrl } from './utils/nav'
import DialogHost from './components/DialogHost.vue'
import ToastHost from './components/ToastHost.vue'
import { useSiteStore } from './stores/site'

const AdminNav = defineAsyncComponent(() => import('./components/AdminNav.vue'))
const QuickNoteDialog = defineAsyncComponent(() => import('./components/QuickNoteDialog.vue'))

// 站点配置全站共用，在应用挂载时拉取一次
// （拿到后会顺便把外观变量写进根元素，见 stores/site.ts 的 applyTheme）
const site = useSiteStore()
const route = useRoute()
const adminArea = computed(() => Boolean(route.meta.requiresAuth))

// 公开页挂载前确认模块状态，深链接与导航使用同一份配置。
const publicModule = computed(() => {
  const name = String(route.name)
  if (name === 'portal') return 'enable_portal'
  if (name === 'cube') return 'enable_tools'
  if (name === 'share') return 'enable_share'
  if (name === 'blog' || name.startsWith('blog-')) return 'enable_blog'
  return null
})

const offline = ref(!navigator.onLine)
const toast = useToast()
function networkChanged() {
  offline.value = !navigator.onLine
  if (!offline.value) {
    toast.success('网络已恢复')
    if (site.error) void site.load(true)
    void site.loadModules()
  }
}
watch(() => site.config?.site_name, name => { if (name) updateBrand(name) })
const indexableRoutes = new Set(['home', 'about', 'portal', 'cube', 'share', 'blog', 'blog-post', 'blog-archive', 'blog-archive-year'])
const moduleClosed = computed(() => Boolean(publicModule.value && site.modulesReady && !site.modules[publicModule.value]))
// 首次导航到子域根路径时，路径始终为 /，需要同时观察路由名称。
watch([() => route.path, () => route.name, moduleClosed], () => {
  beginPage(!moduleClosed.value && indexableRoutes.has(String(route.name)))
  if (moduleClosed.value) setPageMeta({ title: '该板块暂未开放' })
}, { immediate:true })
watch(() => route.query, refreshPageMeta)
onUnmounted(() => {
  window.removeEventListener('offline',networkChanged)
  window.removeEventListener('online',networkChanged)
})
onMounted(() => {
  window.addEventListener('offline',networkChanged)
  window.addEventListener('online',networkChanged)
  // 先用本地缓存把外观渲染出来（同步、不等待网络），避免站点名 / 图标 / 背景
  // 从默认值「跳」成实际值；随后再拉一次最新的覆盖掉。
  site.hydrateFromCache()
  void site.loadModules()
  void site.load(true)
})
</script>

<template>
  <AppBackground
    v-if="!adminArea && route.name !== 'exam-take' && route.name !== 'exam-wrongbook'"
    :theme="site.config?.theme"
    @status="site.backgroundReady = $event === 'ready'"
  />
  <!-- 导航独立于工作区，切换管理页面时保留侧栏滚动位置和快捷键。 -->
  <div v-if="adminArea" class="admin-rail-host"><AdminNav /></div>
  <RouterView v-slot="{ Component, route }">
    <component v-if="adminArea" :is="Component" :key="route.path" />
    <Transition v-else name="page" mode="out-in">
      <PageState v-if="publicModule && !site.modulesReady" kind="loading" title="正在加载页面" />
      <section v-else-if="moduleClosed" class="disabled-page">
        <h1>该板块暂未开放</h1>
        <a class="button" :href="homeUrl('/')">返回首页</a>
      </section>
      <component v-else :is="Component" :key="route.path" />
    </Transition>
  </RouterView>
  <!-- 全局对话框宿主：全站唯一，替代 window.confirm / prompt / alert -->
  <DialogHost />
  <!-- 全局浮层提示：操作结果不挤动页面布局 -->
  <ToastHost />
  <aside v-if="offline" role="status" class="network-note">当前离线，联网后请重试未完成的操作。</aside>
  <!-- 后台全局随手记弹层：放在 App 根部避免切换后台路由时卸载丢草稿 -->
  <QuickNoteDialog v-if="adminArea" />
</template>

<style scoped>
.admin-rail-host {
  position: sticky;
  top: 0;
  z-index: var(--z-nav);
  min-height: 3.5rem;
  background: var(--color-canvas-admin);
}
.disabled-page {
  display: grid;
  min-height: 100dvh;
  place-content: center;
  justify-items: center;
  gap: 1.5rem;
}
.network-note {
  position:fixed; z-index:var(--z-toast); inset:auto 1rem max(1rem,env(safe-area-inset-bottom));
  margin:auto; width:fit-content; max-width:calc(100vw - 2rem); font-size:var(--text-sm);
  color:var(--color-warn); padding:.65rem 1rem; background:var(--color-surface-elevated);
  border-radius:var(--radius-md); border:1px solid var(--color-warn-soft); box-shadow:var(--shadow-popover); pointer-events:none;
}
</style>
