<script setup lang="ts">
import { onMounted } from 'vue'

import { useSiteStore } from './stores/site'

// 站点配置全站共用，在应用挂载时拉取一次
const site = useSiteStore()

onMounted(() => {
  void site.load()
})
</script>

<template>
  <RouterView />
</template>
