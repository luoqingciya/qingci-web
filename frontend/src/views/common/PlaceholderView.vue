<script setup lang="ts">
/**
 * 未上线板块的占位视图。
 *
 * P2 只交付首页；blog / share / admin / exam 的路由结构已按规划书 13.2 就位，
 * 后续阶段把本组件替换为真实视图即可，路由分发逻辑无需改动。
 */
import { computed } from 'vue'
import { useRoute } from 'vue-router'

const route = useRoute()
const area = computed(() => (route.meta.area as string | undefined) ?? '该板块')
</script>

<template>
  <div class="placeholder">
    <p class="placeholder__area">{{ area }}</p>
    <p class="placeholder__text">该板块尚未上线，将在后续阶段交付。</p>
    <RouterLink class="placeholder__link" to="/">返回首页</RouterLink>
  </div>
</template>

<style scoped>
.placeholder {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 0.875rem;
  min-height: 100vh;
  padding: 2rem;
  text-align: center;
}

.placeholder__area {
  margin: 0;
  font-size: 2rem;
  font-weight: 600;
  color: rgba(255, 255, 255, 0.28);
}

.placeholder__text {
  margin: 0;
  color: var(--color-text-muted);
}

.placeholder__link {
  margin-top: 0.75rem;
  color: var(--color-accent);
  font-size: 0.9375rem;
}

.placeholder__link:hover {
  text-decoration: underline;
  text-underline-offset: 3px;
}
</style>
