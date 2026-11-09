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
</script>

<template>
  <nav v-if="totalPages > 1" class="pager">
    <button
      class="pager__button"
      type="button"
      :disabled="page <= 1"
      @click="emit('change', page - 1)"
    >
      上一页
    </button>
    <span class="pager__info">
      {{ page }} / {{ totalPages }}<template v-if="info"> · {{ info }}</template>
    </span>
    <button
      class="pager__button"
      type="button"
      :disabled="page >= totalPages"
      @click="emit('change', page + 1)"
    >
      下一页
    </button>
  </nav>
</template>
