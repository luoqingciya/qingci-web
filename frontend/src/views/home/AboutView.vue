<script setup lang="ts">
/**
 * 关于页（规划书 7.2：独立路由 /about）。
 *
 * 说明：`about_content` 是 Markdown。P2 阶段先按纯文本 + 保留换行渲染，
 * 不做 v-html 注入——Markdown 渲染需要配合 HTML 消毒（DOMPurify 之类），
 * 属 P3 博客模块「markdown-it + highlight.js」的统一决策，届时本页一并接入。
 */
import { onMounted, ref } from 'vue'

import { fetchAbout } from '../../api/home'
import SiteFooter from '../../components/SiteFooter.vue'
import SiteHeader from '../../components/SiteHeader.vue'
import { useSiteStore } from '../../stores/site'

const site = useSiteStore()
const content = ref('')
const loading = ref(true)
const error = ref<string | null>(null)

onMounted(async () => {
  await site.load()
  try {
    const data = await fetchAbout()
    content.value = data.about_content
  } catch (err) {
    error.value = err instanceof Error ? err.message : '内容加载失败'
  } finally {
    loading.value = false
  }
})
</script>

<template>
  <div class="about">
    <!-- 全站统一导航，与首页同一套菜单。area=home：关于页属 home 区域 -->
    <SiteHeader area="home" />

    <main class="about__main">
      <h1 class="about__title">关于</h1>

      <p v-if="loading" class="about__hint">加载中…</p>
      <p v-else-if="error" class="about__hint about__hint--error">{{ error }}</p>
      <pre v-else class="about__content">{{ content }}</pre>

      <RouterLink class="about__back" to="/">← 返回首页</RouterLink>
    </main>

    <SiteFooter :config="site.config" />
  </div>
</template>

<style scoped>
.about {
  display: flex;
  flex-direction: column;
  justify-content: space-between;
  min-height: 100vh;
}

.about__main {
  width: 100%;
  max-width: var(--content-max);
  margin: 0 auto;
  padding: 0 1.5rem 2rem;
}

.about__title {
  margin: 0 0 1.5rem;
  font-size: 1.875rem;
  font-weight: 600;
}

.about__content {
  margin: 0;
  font-family: var(--font-sans);
  font-size: 1rem;
  line-height: 1.9;
  color: var(--color-text);
  white-space: pre-wrap;
  word-break: break-word;
}

.about__hint {
  color: var(--color-text-muted);
}

.about__hint--error {
  color: var(--color-danger);
}

.about__back {
  display: inline-block;
  margin-top: 3rem;
  font-size: 0.875rem;
  color: var(--color-accent);
}

.about__back:hover {
  text-decoration: underline;
  text-underline-offset: 3px;
}
</style>
