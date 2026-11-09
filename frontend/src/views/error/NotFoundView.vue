<script setup lang="ts">
/** 前台 404（规划书 3.10：前台、后台、考试端各自 404）。 */
</script>

<template>
  <div class="not-found">
    <p class="not-found__code" aria-hidden="true">404</p>
    <p class="not-found__text">这个页面不存在，或者已经被移走了。</p>
    <RouterLink class="button" to="/">返回首页</RouterLink>
  </div>
</template>

<style scoped>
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
