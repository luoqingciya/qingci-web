<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { fetchAliases, type Alias } from '../../api/links'
import { postUrl } from '../../utils/nav'
import { formatDateTime } from '../../utils/format'
import ShareLink from '../ShareLink.vue'

const items = ref<Alias[]>([])
const busy = ref(false)
const more = ref(true)
const error = ref('')
async function load() {
  busy.value = true
  error.value = ''
  try {
    const result = await fetchAliases(items.value.at(-1)?.id)
    items.value.push(...result.items)
    more.value = result.more
  } catch (err) { error.value = err instanceof Error ? err.message : '读取失败' }
  finally { busy.value = false }
}
onMounted(load)
</script>
<template>
  <section>
    <p class="hint">修改文章网址后，旧网址会直接跳转到最新地址。草稿与定时发布的文章仅在公开后跳转。</p>
    <article v-for="row in items" :key="row.id">
      <div><strong>{{ row.title }}</strong><small>{{ formatDateTime(row.created_at) }} · {{ row.active ? '301 永久跳转' : '暂未公开' }}</small></div>
      <ShareLink :url="postUrl(row.old)" :display="'/' + row.old" label="旧网址" />
      <ShareLink :url="postUrl(row.slug)" :display="'/' + row.slug" label="现网址" />
    </article>
    <p v-if="error" role="alert">{{ error }}</p>
    <p v-else-if="!items.length && !busy">还没有变更记录。</p>
    <button v-if="more" class="button" :disabled="busy" @click="load">{{ busy ? '加载中…' : error ? '重试' : '查看更多' }}</button>
  </section>
</template>
<style scoped>
.hint, small { display:block; color:var(--color-text-muted); font-size:var(--text-sm); line-height:1.7; }
article { display:grid; grid-template-columns:repeat(3,minmax(0,1fr)); align-items:center; padding-block:1rem; border-bottom:1px solid var(--color-border-soft); gap:1rem; overflow-wrap:anywhere; }
button { margin-block:1rem; }
@media(max-width:55rem) { article { grid-template-columns:minmax(0,1fr); } }
</style>
