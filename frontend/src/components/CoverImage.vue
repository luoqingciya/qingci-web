<script setup lang="ts">
/**
 * 封面图：统一处理响应式资源、空间预留与加载失败回退。
 *
 * 后端不返回图片宽高，无法按真实尺寸预留空间，因此改用**固定宽高比**预留：
 * 图片到达前后容器高度一致，正文不会被推动。代价是非该比例的封面会被裁切
 * （`object-fit: cover`），如需完整展示封面，把 `ratio` 传成 `auto` 即可恢复
 * 「按原图比例、但不预留空间」的旧行为。
 */
import { computed, ref, watch } from 'vue'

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
const variant = computed(() => Array.from(props.alt).reduce((n,c) => n + c.charCodeAt(0), 0) % 4)
const colors = ['#e3c695','#a1c6db','#98c9bb','#c7b3e3']
function retryOriginal(event: Event) {
  const img = event.currentTarget as HTMLImageElement
  if (props.src && img.srcset && img.currentSrc !== img.src) {
    img.removeAttribute('srcset')
    img.src = props.src
  } else failed.value = true
}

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
      :fetchpriority="eager ? 'high' : 'auto'"
      @error="retryOriginal"
    />
    <svg v-else class="cover__fallback" :style="{color:colors[variant]}" aria-hidden="true" viewBox="0 0 480 160" preserveAspectRatio="xMidYMid slice">
      <g :transform="variant % 2 ? 'translate(480 0) scale(-1 1)' : undefined">
        <g fill="currentColor">
          <circle cx="329" cy="64" r="27" /><circle cx="329" cy="64" r="46" fill="none" stroke="currentColor" opacity=".43"/>
          <path d="M0 142 L135 41 196 94 241 66 305 106 388 61 480 123 V160H0Z" opacity=".28" />
        </g>
        <path d="M0 92L116 59 187 120 260 84 324 110 407 84 480 110V160H0Z" fill="#242938" />
        <path v-for="n in 12" :key="n" d="M0 61Q129 125 218 109T480 87" fill="none" stroke="currentColor" stroke-width=".8"
          :transform="'translate(0 '+ n*6 +')'" :opacity=".58-n*.036" />
        <path d="M0 113L100 88 240 146 315 131 414 92 480 114V160H0Z" fill="#131925" />
        <path d="M0 102Q185 4 480 57" fill="none" stroke="currentColor" opacity=".4" />
        <circle cx="183" cy="45" r="3" fill="currentColor" />
      </g>
    </svg>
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
  width:100%; height:100%;
  background:radial-gradient(ellipse at 60% 55%,color-mix(in srgb,currentColor 16%,transparent),transparent 75%),#111621;
}
</style>
