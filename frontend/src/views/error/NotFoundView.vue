<script setup lang="ts">
/** 前台 404（规划书 3.10：前台、后台、考试端各自 404）。 */
</script>

<template>
  <div class="not-found">
    <p class="not-found__code">404</p>
    <p class="not-found__text">这个页面不存在，或者已经被移走了。</p>
    <RouterLink class="not-found__link" to="/">返回首页</RouterLink>
  </div>
</template>

<style scoped>
.not-found {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 1rem;
  min-height: 100vh;
  padding: 2rem;
  text-align: center;
}

.not-found__code {
  margin: 0;
  font-size: 4.5rem;
  font-weight: 700;
  letter-spacing: 0.08em;
  color: rgba(255, 255, 255, 0.14);
}

.not-found__text {
  margin: 0;
  color: var(--color-text-muted);
}

.not-found__link {
  margin-top: 1rem;
  color: var(--color-accent);
  font-size: 0.9375rem;
}

.not-found__link:hover {
  text-decoration: underline;
  text-underline-offset: 3px;
}
</style>
