<script setup lang="ts">
/**
 * 封面图：统一处理响应式资源、空间预留与加载失败回退。
 *
 * 后端不返回图片宽高，无法按真实尺寸预留空间，因此改用**固定宽高比**预留：
 * 图片到达前后容器高度一致，正文不会被推动。代价是非该比例的封面会被裁切
 * （`object-fit: cover`），如需完整展示封面，把 `ratio` 传成 `auto` 即可恢复
 * 「按原图比例、但不预留空间」的旧行为。
 */
import { ref, watch } from 'vue'

import { buildImageSrcset } from '../utils/image'

const props = withDefaults(
  defineProps<{
    src: string | null | undefined
    alt: string
    /** 显示宽度提示：让浏览器在缩略图与原图之间选择 */
    sizes?: string
    /** 预留宽高比；`auto` 表示不预留 */
    ratio?: string
    /** 首屏封面立即加载，其余懒加载 */
    eager?: boolean
  }>(),
  { sizes: '100vw', ratio: '16 / 9', eager: false },
)

const failed = ref(false)

// 切换文章或替换封面后要重新尝试，否则一次失败会一直停留在占位
watch(
  () => props.src,
  () => {
    failed.value = false
  },
)
</script>

<template>
  <div class="cover" :style="{ aspectRatio: ratio }">
    <img
      v-if="src && !failed"
      class="cover__image"
      :src="src"
      :srcset="buildImageSrcset(src) ?? undefined"
      :sizes="sizes"
      :alt="alt"
      :loading="eager ? 'eager' : 'lazy'"
      decoding="async"
      @error="failed = true"
    />
    <span v-else class="cover__fallback" role="img" :aria-label="`${alt}：封面未显示`" />
  </div>
</template>

<style scoped>
.cover {
  position: relative;
  overflow: hidden;
  border-radius: var(--radius);
  background: var(--color-surface-soft);
}

.cover__image {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: cover;
}

/* 失败占位：保持容器尺寸，避免图片缺失时布局塌陷 */
.cover__fallback {
  position: absolute;
  inset: 0;
  display: block;
  background: var(--color-surface);
  border: 1px solid var(--color-border-soft);
}
</style>
