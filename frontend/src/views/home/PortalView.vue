<script setup lang="ts">
import { onMounted } from 'vue'
import PortalDirectory from '../../components/PortalDirectory.vue'
import SiteFooter from '../../components/SiteFooter.vue'
import SiteHeader from '../../components/SiteHeader.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { useSiteStore } from '../../stores/site'

const site = useSiteStore()
onMounted(() => setPageMeta({ title: '服务导航', description: '常用服务与实用工具，一站直达。' }))
</script>

<template>
  <div class="portal-page public-site">
    <SiteHeader area="home" />
    <main><PortalDirectory /></main>
    <SiteFooter :config="site.config" landscape />
  </div>
</template>

<style scoped>
.portal-page {
  display: flex;
  flex-direction: column;
  min-height: 100dvh;
}
main {
  flex: 1;
  width: 100%;
  max-width: var(--content-max);
  margin: 0 auto;
  padding: 2rem 1rem 3.5rem;
}
</style>
