<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import { fetchSharing, saveSharing } from '../../api/links'
import type { SharingDefaults } from '../../api/types/home'
import { useSiteStore } from '../../stores/site'
import { useFormGuard } from '../../composables/useFormGuard'
import { useToast } from '../../composables/useToast'
import { formatShareTitle } from '../../composables/usePageMeta'
import PageState from '../PageState.vue'

const site = useSiteStore()
const toast = useToast()
const draft = ref<SharingDefaults>()
const saved = ref('')
const busy = ref(false)
const error = ref('')
const name = computed(() => site.config?.site_name || '清辞')
const cover = computed(() => {
  const raw = draft.value?.cover.trim()
  return raw && /^(https:\/\/|\/uploads\/)/i.test(raw) ? raw : site.config?.hero_images?.[0] || '/lake-card.jpg'
})
function fallback(event: Event) {
  const img = event.target as HTMLImageElement
  if (img.getAttribute('src') !== '/lake-card.jpg') img.src = '/lake-card.jpg'
}
async function load() {
  error.value = ''
  try {
    draft.value = await fetchSharing()
    saved.value = JSON.stringify(draft.value)
  } catch (err) { error.value = err instanceof Error ? err.message : '读取失败' }
}
async function save() {
  if (!draft.value || busy.value) return
  busy.value = true
  try {
    draft.value = await saveSharing(draft.value)
    saved.value = JSON.stringify(draft.value)
    if (site.config) site.setConfig({ ...site.config, sharing: draft.value })
    toast.success('分享卡片已更新')
  } catch (err) { toast.error(err instanceof Error ? err.message : '保存失败') }
  finally { busy.value = false }
}
const changed = computed(() => Boolean(draft.value && saved.value !== JSON.stringify(draft.value)))
useFormGuard(changed, busy, true)
onMounted(load)
</script>
<template>
  <PageState v-if="error" kind="error" :title="error" action-label="重试" @action="load" />
  <PageState v-else-if="!draft" kind="loading" title="正在读取分享设置" />
  <form v-else @submit.prevent="save">
    <fieldset :disabled="busy">
      <label>标题模板<input class="input" v-model="draft.title_template" maxlength="100" placeholder="{title} · {site}" />
        <small>填写模板时保留一个 {title}，可用 {site} 表示站名。留空沿用原标题。</small>
      </label>
      <label>默认摘要<textarea class="input" v-model="draft.summary" rows="3" maxlength="200" placeholder="没有页面摘要时显示，最多 200 字" /></label>
      <label>默认封面<input v-model.trim="draft.cover" class="input" maxlength="1024" placeholder="https://… 或 /uploads/…" />
        <small>优先使用文章封面或动态首图。留空时使用站点头图。</small>
      </label>
      <div class="actions">
        <button class="button" type="button" @click="draft = { title_template: '', cover: '', summary: '' }">恢复默认</button>
        <button class="button button--primary" :disabled="!changed || busy">{{ busy ? '保存中…' : '保存设置' }}</button>
        <small role="status">{{ busy ? '正在更新' : changed ? '有未保存的修改' : '已同步' }}</small>
      </div>
    </fieldset>
    <div class="sample">
      <small>卡片预览</small>
      <article>
        <img :src="cover" referrerpolicy="no-referrer" alt="" @error="fallback" />
        <strong>{{ formatShareTitle('山间的第一场雪', name, draft.title_template) }}</strong>
        <p>{{ draft.summary || site.config?.tagline || '山间的第一场雪' }}</p>
      </article>
    </div>
  </form>
</template>
<style scoped>
form { display:grid; grid-template-columns:minmax(0,1.4fr) minmax(0,1fr); gap:clamp(1.25rem,5vw,4rem); align-items:start; }
fieldset,label,.sample { min-width:0; display:grid; gap:.6rem; padding:0; margin:0; border:none; }
fieldset { gap:1.4rem; }
textarea { resize:vertical; }
small,p { color:var(--color-text-muted); font-size:var(--text-sm); line-height:1.65; }
.actions { display:flex; gap:.75rem; flex-wrap:wrap; }
article { overflow:hidden; overflow-wrap:anywhere; background:var(--color-surface); border:1px solid var(--color-border-soft); border-radius:var(--radius-lg); }
img { display:block; width:100%; aspect-ratio:1.91; object-fit:cover; }
strong, p { display:block; margin:1rem 1.25rem; }
@media(max-width:52rem) { form { grid-template-columns:minmax(0,1fr); } }
</style>
