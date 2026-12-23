<script setup lang="ts">
/**
 * 前台 404（规划书 3.10：前台、后台、考试端各自 404）。
 *
 * 「返回首页」必须是**跨区域**的绝对地址：生产环境各板块在不同子域，
 * 用 ``to="/"`` 会在 exam. 子域原地打转，点几次都还是 404。
 */
import LakeNight from '../../components/LakeNight.vue'
import { beginPage, setPageMeta } from '../../composables/usePageMeta'
import { computed } from 'vue'
import { homeUrl, resolveArea } from '../../utils/nav'

beginPage(false)
setPageMeta({ title:'没有找到这个页面' })
const canGoBack = history.length > 1
const area = computed(() => resolveArea(window.location.hostname))
const backUrl = computed(() => homeUrl('/'))
const backLabel = computed(() => (area.value === 'home' ? '返回首页' : '返回主站'))
</script>

<template>
  <div class="not-found public-site">
    <LakeNight distant />
    <p class="not-found__code" aria-hidden="true">404</p>
    <h1>没有找到这个页面</h1>
    <p class="not-found__text">地址可能有误，或内容已经移走。</p>
    <div class="not-found__actions">
      <a v-if="area !== 'home'" class="button" :href="backUrl">{{ backLabel }}</a>
      <RouterLink v-else class="button" to="/">{{ backLabel }}</RouterLink>
      <button v-if="canGoBack" class="button" type="button" @click="$router.back()">返回上一页</button>
    </div>
  </div>
</template>

<style scoped>
h1 { margin:0; font-size:var(--text-xl); }
.not-found {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 1.25rem;
  min-height: 100vh;
  padding: 2rem;
  text-align: center;
}

.not-found__actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.75rem;
  justify-content: center;
}

/* 404 是装饰而不是内容：用主色渐变 + 低透明度，让它退成背景的一部分。
   改版前用的是 `--color-border`（淡金 0.22），在纯黑上几乎看不见，
   整页只剩两行小字。 */
.not-found__code {
  margin: 0;
  background: var(--gradient-accent);
  -webkit-background-clip: text;
  background-clip: text;
  color: transparent;
  font-size: clamp(5rem, 14vw, 9rem);
  font-weight: 700;
  line-height: 1;
  letter-spacing: 0.02em;
  opacity: 0.45;
}

.not-found__text {
  margin: 0;
  font-size: var(--text-base);
  color: var(--color-text-muted);
}
</style>
