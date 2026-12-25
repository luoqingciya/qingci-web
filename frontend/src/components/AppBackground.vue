<script setup lang="ts">
import { ref, watch } from 'vue'

import type { SiteTheme } from '../api/types'

const props = defineProps<{ theme?: SiteTheme | null; preview?: boolean }>()
const emit = defineEmits<{ status: [state: 'empty' | 'loading' | 'ready' | 'error'] }>()
const ratio = ref(0)

// 图片可用后再撤下默认夜景和启用遮罩。切换图片时忽略旧请求的结果。
watch(() => props.theme?.background_image, (url, _, onCleanup) => {
  ratio.value = 0
  if (!url) {
    emit('status', 'empty')
    return
  }
  emit('status', 'loading')
  const image = new Image()
  image.onload = () => {
    ratio.value = image.naturalWidth / image.naturalHeight
    emit('status', 'ready')
  }
  image.onerror = () => emit('status', 'error')
  onCleanup(() => { image.onload = image.onerror = null })
  image.src = url
}, { immediate: true })
</script>

<template>
  <div class="app-bg" aria-hidden="true" :class="{
    'app-bg--plain': !ratio,
    'app-bg--preview': preview,
    'app-bg--scroll': ratio && !preview && theme?.background_fixed === false,
  }">
    <template v-if="ratio">
      <div class="app-bg__image" :style="{ '--bg-ratio': ratio }"></div>
      <div class="app-bg__veil"></div>
    </template>
  </div>
</template>
