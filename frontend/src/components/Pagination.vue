<script setup lang="ts">
/**
 * 通用分页控件：上一页 / 「第 x / y 页」/ 下一页。
 *
 * 视觉来自 global.css 的 `.pager` / `.pager__button` / `.pager__info`
 * （与 `.button` 同属基础组件层）。页码切换只上报意图（``change``），
 * 路由跳转或重新拉数据由使用方决定。
 */
const props = defineProps<{
  /** 当前页（从 1 起） */
  page: number
  /** 总页数；≤1 时不渲染 */
  totalPages: number
  /** 附加信息，如「共 N 份」，显示在页码之后 */
  info?: string
}>()

const emit = defineEmits<{ change: [page: number] }>()

function jump(event: Event) {
  const field = event.target as HTMLInputElement
  const target = Math.min(props.totalPages, Math.max(1, Math.trunc(field.valueAsNumber)))
  field.value = String(props.page)
  if (Number.isFinite(target) && target !== props.page) emit('change', target)
}
</script>

<template>
  <nav v-if="totalPages > 1" class="pager" aria-label="分页">
    <button v-if="totalPages > 5" class="pager__button" type="button" :disabled="page <= 1" @click="emit('change', 1)">首页</button>
    <button
      class="pager__button"
      type="button"
      :disabled="page <= 1"
      @click="emit('change', page - 1)"
    >
      上一页
    </button>
    <span class="pager__info">
      <input v-if="totalPages > 5" type="number" min="1" :max="totalPages" :value="page"
        aria-label="跳转页码" @change="jump" @keydown.enter.prevent="jump" />
      <template v-else>{{ page }}</template> / {{ totalPages }}<template v-if="info"> · {{ info }}</template>
    </span>
    <button
      class="pager__button"
      type="button"
      :disabled="page >= totalPages"
      @click="emit('change', page + 1)"
    >
      下一页
    </button>
    <button v-if="totalPages > 5" class="pager__button" type="button" :disabled="page >= totalPages" @click="emit('change', totalPages)">末页</button>
  </nav>
</template>

<style scoped>
.pager { flex-wrap: wrap; }
.pager input { width: 4.5rem; padding: .25rem; color: inherit; background: transparent; border: 1px solid var(--color-border); border-radius: var(--radius-sm); }
</style>
