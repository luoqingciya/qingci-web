<script setup lang="ts">
import { onMounted } from 'vue'

import AppBackground from './components/AppBackground.vue'
import DialogHost from './components/DialogHost.vue'
import { useSiteStore } from './stores/site'

// 站点配置全站共用，在应用挂载时拉取一次
// （拿到后会顺便把外观变量写进根元素，见 stores/site.ts 的 applyTheme）
const site = useSiteStore()

onMounted(() => {
  void site.load()
})
</script>

<template>
  <AppBackground />
  <RouterView />
  <!-- 全局对话框宿主：全站唯一，替代 window.confirm / prompt / alert -->
  <DialogHost />
</template>
