<script setup lang="ts">
import { ref, watch } from 'vue'

import { backgroundSource } from '../utils/background'
import type { SiteTheme } from '../api/types'

const props = defineProps<{ theme?: SiteTheme | null; preview?: boolean }>()
const emit = defineEmits<{ status: [state: 'empty' | 'loading' | 'ready' | 'error'] }>()
const ratio = ref(0)
const mobile = ref<string>()

// 图片可用后再撤下默认夜景和启用遮罩。切换图片时忽略旧请求的结果。
watch(() => props.theme?.background_image, (url, _, onCleanup) => {
  ratio.value = 0
  mobile.value = undefined
  if (!url) {
    emit('status', 'empty')
    return
  }
  emit('status', 'loading')
  const connection = (navigator as Navigator & { connection?: { saveData?: boolean; effectiveType?: string } }).connection
  const src = props.preview ? url : backgroundSource(url, window.innerWidth, connection)
  const image = new Image()
  image.fetchPriority = 'low'
  let variant = src !== url
  image.onload = () => {
    if (variant) mobile.value = 'url("' + src + '")'
    ratio.value = image.naturalWidth / image.naturalHeight
    emit('status', 'ready')
  }
  image.onerror = () => {
    if (!variant) { emit('status', 'error'); return }
    variant = false
    image.src = url
  }
  onCleanup(() => { image.onload = image.onerror = null })
  image.src = src
}, { immediate: true })
</script>

<template>
  <div class="app-bg" aria-hidden="true" :class="{
    'app-bg--plain': !ratio,
    'app-bg--preview': preview,
    'app-bg--scroll': ratio && !preview && theme?.background_fixed === false,
  }">
    <template v-if="ratio">
      <div class="app-bg__image" :style="{ '--bg-ratio': ratio, '--bg-image': mobile }"></div>
      <div class="app-bg__veil"></div>
    </template>
  </div>
</template>
