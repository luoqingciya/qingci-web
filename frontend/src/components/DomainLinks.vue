<script setup lang="ts">
import { areaPath } from '../utils/nav'
defineProps<{ domain: string; from: 'sites' | 'portal' | 'certs' | 'proxy' }>()
const links = [
  { key:'certs', title:'证书', route:'/certs' },
  { key:'proxy', title:'反代', route:'/certs' },
  { key:'portal', title:'服务', route:'/portal' },
  { key:'sites', title:'站点', route:'/sites' },
]
</script>
<template>
  <div v-if="domain" class="related">
    <RouterLink v-for="link in links.filter(l => l.key !== from)" :key="link.key"
      :to="{ path:areaPath('admin',link.route), query:{ domain, tab:link.route === '/certs' ? link.key : undefined } }">
      {{ link.title }}
    </RouterLink>
  </div>
</template>
<style scoped>
.related { display:flex; flex-wrap:wrap; gap:.75rem; margin-top:.35rem; color:var(--color-text-muted); font-weight:400; font-size:var(--text-xs); }
.related a:hover, .related a:focus-visible { color:var(--color-accent); text-decoration:underline; }
</style>
