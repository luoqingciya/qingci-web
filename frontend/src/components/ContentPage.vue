<script setup lang="ts">
/**
 * 内容页外壳：顶部站点标识 + 板块导航，底部页脚。
 *
 * 博客、归档等前台页面共用，避免每页重复写导航与页脚。
 */
import { computed } from 'vue'

import SiteFooter from './SiteFooter.vue'
import { useSiteStore } from '../stores/site'
import { areaPath, homeUrl } from '../utils/nav'

const site = useSiteStore()

const blogHome = computed(() => areaPath('blog'))
const archivePath = computed(() => areaPath('blog', '/archive'))
const aboutUrl = computed(() => homeUrl('/about'))
const adminUrl = computed(() => areaPath('admin'))
</script>

<template>
  <div class="shell">
    <header class="shell__header">
      <RouterLink class="shell__brand" :to="blogHome">
        {{ site.config?.site_name ?? 'qingci-web' }}
      </RouterLink>
      <nav class="shell__nav">
        <RouterLink class="shell__link" :to="blogHome">文章</RouterLink>
        <RouterLink class="shell__link" :to="archivePath">归档</RouterLink>
        <a class="shell__link" :href="aboutUrl">关于</a>
        <RouterLink class="shell__link shell__link--muted" :to="adminUrl">
          后台
        </RouterLink>
      </nav>
    </header>

    <main class="shell__main">
      <slot />
    </main>

    <SiteFooter :config="site.config" />
  </div>
</template>

<style scoped>
.shell {
  display: flex;
  flex-direction: column;
  min-height: 100vh;
}

.shell__header {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 1rem;
  max-width: 52rem;
  margin: 0 auto;
  padding: 2rem 1.25rem 1.5rem;
  width: 100%;
}

.shell__brand {
  font-size: 1.125rem;
  font-weight: 600;
  letter-spacing: 0.03em;
}

.shell__nav {
  display: flex;
  flex-wrap: wrap;
  gap: 1.25rem;
  font-size: 0.875rem;
}

.shell__link {
  color: rgba(232, 234, 237, 0.72);
  transition: color 0.2s ease;
}

.shell__link:hover,
.shell__link.router-link-active {
  color: var(--color-text);
}

.shell__link--muted {
  opacity: 0.6;
}

.shell__main {
  flex: 1;
  width: 100%;
  max-width: 52rem;
  margin: 0 auto;
  padding: 0 1.25rem 3rem;
}
</style>
