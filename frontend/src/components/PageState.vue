<script setup lang="ts">
/** 页面级状态保持内联；仅明显等待才出现静态骨架，不制造短请求闪烁。 */
import { onBeforeUnmount, ref, watch } from 'vue'

const props = withDefaults(defineProps<{
  kind: 'loading' | 'error' | 'empty'
  title: string
  description?: string
  actionLabel?: string
}>(), { description: '', actionLabel: '' })
const emit = defineEmits<{ action: [] }>()
const showSkeleton = ref(false)
let timer: ReturnType<typeof setTimeout> | undefined
watch(() => props.kind, (kind) => {
  clearTimeout(timer)
  showSkeleton.value = false
  if (kind === 'loading') timer = setTimeout(() => { showSkeleton.value = true }, 180)
}, { immediate: true })
onBeforeUnmount(() => clearTimeout(timer))
</script>

<template>
  <section class="page-state" :class="`page-state--${kind}`" :aria-busy="kind === 'loading'">
    <div :role="kind === 'error' ? 'alert' : 'status'" aria-atomic="true">
      <p class="page-state__title">{{ title }}</p>
      <p v-if="description" class="page-state__description">{{ description }}</p>
    </div>
    <div v-if="showSkeleton" class="page-state__skeleton" aria-hidden="true">
      <span /><span /><span />
    </div>
    <button v-if="actionLabel && kind !== 'loading'" class="button" type="button" @click="emit('action')">
      {{ actionLabel }}
    </button>
  </section>
</template>

<style scoped>
/* 空态 / 错误态在页面里是**独立的一段**，不是列表的补充说明。
   改版前它贴左上角、只有 8rem 高，整页只剩一条错误时看着像渲染失败。
   现在居中并给足留白，它才像一个「状态」。 */
.page-state {
  display: grid;
  align-content: center;
  justify-items: center;
  gap: 0.85rem;
  min-height: 14rem;
  padding: 2.5rem 1rem;
  text-align: center;
}

.page-state__title {
  margin: 0;
  font-size: var(--text-lg);
  font-weight: 600;
}

.page-state__description {
  max-width: 32rem;
  margin: 0.4rem 0 0;
  font-size: var(--text-sm);
  line-height: 1.75;
}

.page-state__skeleton {
  display: grid;
  gap: 0.6rem;
  width: min(100%, 30rem);
}

.page-state__skeleton span {
  display: block;
  height: 0.7rem;
}

.page-state__skeleton span:nth-child(2) {
  width: 85%;
}

.page-state__skeleton span:nth-child(3) {
  width: 65%;
}
</style>
