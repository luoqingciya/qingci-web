<script setup lang="ts">
/**
 * 关于页（规划书 7.2：独立路由 /about）。
 *
 * 说明：`about_content` 是 Markdown，用 `composables/useMarkdown.ts` 渲染
 * （markdown-it `html:false` + DOMPurify 双层消毒，故 `v-html` 安全），
 * 与博客详情页同一套排版（`.markdown` 样式已在 global.css）。
 */
import { computed, onMounted, ref } from 'vue'

import { fetchAbout } from '../../api/home'
import SiteFooter from '../../components/SiteFooter.vue'
import SiteHeader from '../../components/SiteHeader.vue'
import { renderMarkdown } from '../../composables/useMarkdown'
import { useSiteStore } from '../../stores/site'

const site = useSiteStore()
const content = ref('')
const loading = ref(true)
const error = ref<string | null>(null)

// 渲染结果已通过 markdown-it(html:false) 与 DOMPurify 双层消毒，
// 因此这里用 v-html 是安全的（见 composables/useMarkdown.ts）
const html = computed(() => renderMarkdown(content.value))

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
      <div v-else class="markdown" v-html="html" />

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
  /* 阅读宽度（比列表页的 --content-max 窄）：关于页是阅读型页面，
     用列表页的 68rem 会让正文贴左、右侧留出大片空白。 */
  max-width: var(--content-read);
  margin: 0 auto;
  padding: 0 1.5rem 2rem;
}

.about__title {
  margin: 0 0 1.5rem;
  font-size: 1.875rem;
  font-weight: 600;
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
