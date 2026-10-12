<script setup lang="ts">
/**
 * 全站背景层。
 *
 * 两片叠在一起：
 * - 图片层：只有后台设置了背景图才显示，负责模糊（`--bg-blur`）；
 * - 遮罩层：按 `--bg-dim` 压暗，**保证任何背景图上文字都能看清**。
 *
 * 没设置背景图时图片层隐藏，露出 `global.css` 里的夜空渐变 + 三团柔光，
 * 所以「不配置」也是一套完整外观，而不是白底。
 *
 * 变量由 `stores/site.ts` 写在根元素上，这里只负责摆放，不参与取值逻辑。
 */
import { computed } from 'vue'

import { useSiteStore } from '../stores/site'

const site = useSiteStore()

const hasImage = computed(() => Boolean(site.config?.theme?.background_image))
</script>

<template>
  <div class="app-bg" :class="{ 'app-bg--plain': !hasImage }" aria-hidden="true">
    <div class="app-bg__image"></div>
    <div class="app-bg__veil"></div>
  </div>
</template>
