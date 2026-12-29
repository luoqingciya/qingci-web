<script setup lang="ts">
import { Feather, ArrowUpRight, ArrowLeft } from '@lucide/vue'
/**
 * 关于页（规划书 7.2：独立路由 /about）。
 *
 * 说明：`about_content` 是 Markdown，用 `composables/useMarkdown.ts` 渲染
 * （markdown-it `html:false` + DOMPurify 双层消毒，故 `v-html` 安全），
 * 与博客详情页同一套排版（`.markdown` 样式已在 global.css）。
 */
import { computed, onMounted, ref } from 'vue'

import { fetchAbout } from '../../api/home'
import BackToTop from '../../components/BackToTop.vue'
import PageState from '../../components/PageState.vue'
import SiteFooter from '../../components/SiteFooter.vue'
import SiteHeader from '../../components/SiteHeader.vue'
import { renderMarkdown } from '../../composables/useMarkdown'
import { contactHref } from '../../utils/nav'
import { setPageMeta } from '../../composables/usePageMeta'
import { useSiteStore } from '../../stores/site'

const site = useSiteStore()
const links = computed(() => (site.config?.social_links ?? []).flatMap(link => {
  const url = contactHref(link.url)
  return url ? [{ ...link, url }] : []
}))
const content = ref('')
const loading = ref(true)
const error = ref<string | null>(null)

// 渲染结果已通过 markdown-it(html:false) 与 DOMPurify 双层消毒，
// 因此这里用 v-html 是安全的（见 composables/useMarkdown.ts）
const html = computed(() => renderMarkdown(content.value))

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    const data = await fetchAbout()
    content.value = data.about_content
  } catch (err) {
    error.value = err instanceof Error ? err.message : '内容加载失败'
  } finally {
    loading.value = false
  }
}

onMounted(() => {
  setPageMeta({ title: '关于', description: '站点与作者介绍。' })
  void site.load()
  void load()
})
</script>

<template>
  <div class="about public-site">
    <!-- 全站统一导航，与首页同一套菜单。area=home：关于页属 home 区域 -->
    <SiteHeader area="home" />

    <main class="about__main">
      <!-- 画布：与其它内容页同一套承载面。关于页是纯阅读页，画布比列表页窄
           （--content-read + 内边距），宽度本身就在提示「这里读，不用扫」。 -->
      <div class="about__canvas">
        <header class="profile">
          <div class="identity" aria-hidden="true"><Feather :size="32" /></div>
          <div>
            <h1 class="about__title">关于 {{ site.config?.site_name }}</h1>
            <p v-if="site.config?.tagline">{{ site.config.tagline }}</p>
            <nav v-if="links.length" aria-label="社交主页">
              <a v-for="link in links" :key="link.url" :href="link.url" target="_blank" rel="noopener noreferrer">
                {{ link.name }} <ArrowUpRight :size="14" />
              </a>
            </nav>
          </div>
        </header>

        <PageState v-if="loading" kind="loading" title="正在加载内容" />
        <PageState
          v-else-if="error"
          kind="error"
          title="内容加载失败"
          :description="error"
          action-label="重试"
          @action="load"
        />
        <PageState
          v-else-if="!content.trim()"
          kind="empty"
          title="暂时还没有关于页内容"
        />
        <div v-else class="markdown" v-html="html" />

        <RouterLink class="about__back" to="/"><ArrowLeft :size="16" /> 返回首页</RouterLink>
      </div>
    </main>

    <SiteFooter :config="site.config" landscape />
    <BackToTop />
  </div>
</template>

<style scoped>
.about {
  display: flex;
  flex-direction: column;
  min-height: 100vh;
}

/* 阅读型页面：画布宽度按最佳阅读行宽（--content-read）给，而不是列表页的 68rem。
   用列表页宽度会让正文贴左、右侧空出一大片，看起来像没写完。 */
.about__main {
  flex: 1;
  width: min(calc(var(--content-read) + 4.5rem), calc(100% - 2rem));
  margin: 1.25rem auto 2.5rem;
}

.about__canvas {
  padding: var(--space-8) var(--space-8) var(--space-10);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-xl);
  background: var(--color-canvas);
  box-shadow: var(--shadow-canvas);
}

.about__title {
  margin: 0 0 1.75rem;
  font-size: var(--text-2xl);
  font-weight: 600;
  line-height: 1.25;
  letter-spacing: -0.02em;
}

.about__hint {
  margin: 0;
  font-size: var(--text-base);
  line-height: 1.8;
  color: var(--color-text-muted);
}

.about__hint--error {
  color: var(--color-danger);
}

.about__back {
  display: inline-block;
  margin-top: 2.5rem;
  font-size: var(--text-sm);
  color: var(--color-text-muted);
}

.about__back:hover {
  color: var(--color-accent);
}

@media (max-width: 48rem) {
  .about__main {
    width: calc(100% - 1rem);
    margin: 0.75rem auto 1.5rem;
  }

  .about__canvas {
    padding: 1.25rem 1.25rem 2rem;
  }
}
.profile { display:flex; align-items:center; gap:1.4rem; padding-bottom:1.5rem; margin-bottom:1.5rem; border-bottom:1px solid var(--color-border-soft); overflow-wrap:anywhere; }
.profile h1 { margin:0; font-size:clamp(1.4rem,3vw,2rem); }
.profile p { color:var(--color-text-muted); margin:.35rem 0 0; }
.identity { flex:none; border:1px solid var(--color-accent-border); color:var(--color-accent); border-radius:50%; display:grid; place-items:center;
  width:4.5rem; aspect-ratio:1; background:radial-gradient(circle,var(--color-accent-soft),transparent); }
.profile nav { display:flex; flex-wrap:wrap; gap:.2rem 1rem; }
.profile a,.about__back { display:inline-flex; align-items:center; gap:.3rem; min-height:44px; color:var(--color-accent); font-size:var(--text-sm); }
@media(max-width:34rem){.profile { flex-direction:column; align-items:flex-start; gap:.8rem; }}
</style>
