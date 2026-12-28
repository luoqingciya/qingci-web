<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { RefreshCw } from '@lucide/vue'
import { fetchSearchStatus, rebuildSearch, type SearchStatus } from '../../api/search'
import { useDialog } from '../../composables/useDialog'
import { useToast } from '../../composables/useToast'

const dialog = useDialog()
const toast = useToast()
const status = ref<SearchStatus>()
const busy = ref<'refresh' | 'rebuild'>()
const error = ref('')
const fields = computed(() => [
  ['posts', '公开文章'], ['questions', '题库'],
  ...(status.value?.index_shares ? [['shares', '生活动态']] : []),
])
const description = computed(() => {
  if (error.value) return error.value
  if (busy.value === 'rebuild') return '正在同步已发布文章与题库，期间搜索结果可能不完整。'
  if (!status.value) return '正在检查搜索服务…'
  if (!status.value.enabled) return '当前使用数据库搜索文章。可在部署配置中启用 Meilisearch。'
  if (!status.value.available) return 'Meilisearch 暂不可用，已回退到数据库搜索文章。'
  return status.value.index_shares ? 'Meilisearch 已连接，动态检索已开启。' : 'Meilisearch 已连接，动态检索已关闭。'
})
async function refresh() {
  if (busy.value) return
  busy.value = 'refresh'
  error.value = ''
  try { status.value = await fetchSearchStatus() }
  catch { status.value = undefined; error.value = '无法读取索引状态，请重试。' }
  finally { busy.value = undefined }
}
async function rebuild() {
  if (busy.value || !await dialog.confirm({
    title: '重建搜索索引', confirmText: '开始重建',
    message: '此操作会清空当前搜索索引并从数据库重新同步，重建期间搜索结果可能暂时不完整。',
  })) return
  busy.value = 'rebuild'
  try {
    await rebuildSearch()
    toast.success('搜索索引已重建')
  } catch { toast.error('未能确认重建完成，请稍后刷新索引状态。') }
  finally { busy.value = undefined; await refresh() }
}
onMounted(refresh)
</script>

<template>
  <section class="st-card" :aria-busy="Boolean(busy)">
    <div class="st-card__head">
      <div class="st-card__head-info">
        <h2 class="st-card__title">全文搜索</h2>
        <p class="st-card__desc" role="status">{{ description }}</p>
      </div>
      <div class="tools">
        <button class="button button--sm" type="button" :disabled="Boolean(busy)" @click="refresh">
          <RefreshCw :size="15" aria-hidden="true" /> 刷新
        </button>
        <button v-if="status?.available" class="button button--sm button--primary" type="button"
          :disabled="Boolean(busy)" @click="rebuild">{{ busy === 'rebuild' ? '重建中…' : '重建索引' }}</button>
      </div>
    </div>
    <div v-if="status?.available" class="counts">
      <span v-for="[key, label] in fields" :key="key">{{ label }}
        <strong>{{ status.indexes?.[key]?.numberOfDocuments ?? '未建索引' }}</strong>
      </span>
    </div>
  </section>
</template>

<style scoped src="./settings-shared.css"></style>
<style scoped>
.st-card__head:only-child { border: 0; padding: 0; }
@media (max-width: 34rem) {
  .st-card__head { flex-direction: column; }
}
.tools, .counts { display:flex; flex-wrap:wrap; gap:.6rem; }
.counts { gap:1.6rem; color:var(--color-text-secondary); font-size:.9rem; }
strong { color:var(--color-accent); margin-left:.3rem; font-variant-numeric:tabular-nums; }
</style>
