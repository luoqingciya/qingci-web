<script setup lang="ts">
import { computed, defineAsyncComponent, onMounted } from 'vue'
import { useRoute } from 'vue-router'

import AppBackground from './components/AppBackground.vue'
import DialogHost from './components/DialogHost.vue'
import ToastHost from './components/ToastHost.vue'
import { useSiteStore } from './stores/site'

const QuickNoteDialog = defineAsyncComponent(() => import('./components/QuickNoteDialog.vue'))

// 站点配置全站共用，在应用挂载时拉取一次
// （拿到后会顺便把外观变量写进根元素，见 stores/site.ts 的 applyTheme）
const site = useSiteStore()
const route = useRoute()
const showQuickNote = computed(() => Boolean(route.meta.requiresAuth))

onMounted(() => {
  // 先用本地缓存把外观渲染出来（同步、不等待网络），避免站点名 / 图标 / 背景
  // 从默认值「跳」成实际值；随后再拉一次最新的覆盖掉。
  site.hydrateFromCache()
  void site.load(true)
})
</script>

<template>
  <AppBackground v-if="!showQuickNote && route.name !== 'exam-take' && route.name !== 'exam-wrongbook'" />
  <!--
    页面切换加淡入淡出。
    `mode="out-in"`：旧页面先淡出、新页面再淡入，否则两个页面会叠在一起。
    `:key="route.path"` 强制换页时重新挂载，避免复用组件留下上一页的视觉残留。
    （跨板块的整页跳转不走这里，那由 CSS 的 `@view-transition` 负责，见 global.css。）
  -->
  <RouterView v-slot="{ Component, route }">
    <Transition name="page" mode="out-in">
      <component :is="Component" :key="route.path" />
    </Transition>
  </RouterView>
  <!-- 全局对话框宿主：全站唯一，替代 window.confirm / prompt / alert -->
  <DialogHost />
  <!-- 全局浮层提示：操作结果不挤动页面布局 -->
  <ToastHost />
  <!-- 后台全局随手记弹层：放在 App 根部避免切换后台路由时卸载丢草稿 -->
  <QuickNoteDialog v-if="showQuickNote" />
</template>
