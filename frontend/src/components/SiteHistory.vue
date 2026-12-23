<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { fetchSiteReleases, restoreSiteRelease, type SiteRelease, type StaticSite } from '../api/platform'
import { useToast } from '../composables/useToast'
import { formatDateTime } from '../utils/format'

const props = defineProps<{ site: StaticSite }>()
const emit = defineEmits<{ close: []; restored: [] }>()
const toast = useToast()
const modal = ref<HTMLDialogElement>()
const releases = ref<SiteRelease[]>([])
const selected = ref<number>()
const loading = ref(true)
const busy = ref(false)
const error = ref('')
onMounted(async () => {
  modal.value?.showModal()
  try { releases.value = (await fetchSiteReleases(props.site.id)).items }
  catch (e) { error.value = e instanceof Error ? e.message : '读取失败' }
  finally { loading.value = false }
})
async function restore() {
  if (!selected.value || busy.value) return
  busy.value = true
  try {
    await restoreSiteRelease(props.site.id, selected.value)
    toast.success('已回滚，原内容保存在历史版本中')
    emit('restored')
    modal.value?.close()
  } catch (e) { error.value = e instanceof Error ? e.message : '回滚失败' }
  finally { busy.value = false }
}
</script>
<template>
  <dialog ref="modal" class="admin-modal" aria-label="部署历史" @close="emit('close')" @cancel="busy && $event.preventDefault()">
    <header><strong>{{ site.name }} · 部署历史</strong><button class="link" :disabled="busy" @click="modal?.close()">关闭</button></header>
    <p>当前版本 · {{ site.last_deployed_at ? formatDateTime(site.last_deployed_at) : '未部署' }} · {{ site.file_count }} 文件</p>
    <p class="muted">保留最近 5 份文件快照，按被替换时间排列。回滚会保存当前内容，域名与访问设置保持不变。</p>
    <p v-if="loading">加载中…</p>
    <p v-else-if="!error && !releases.length">暂无历史版本</p>
    <article v-for="r in releases" :key="r.version">
      <div>{{ formatDateTime(new Date(r.version).toISOString()) }} · {{ r.file_count }} 文件 · {{ (r.total_bytes/1024).toFixed(1) }} KB</div>
      <template v-if="selected === r.version">
        <strong>确认覆盖线上文件？</strong>
        <button class="button" :disabled="busy" @click="selected = undefined">取消</button>
        <button class="button danger" :disabled="busy" @click="restore">{{ busy ? '回滚中…' : '确认回滚' }}</button>
      </template>
      <button v-else class="link" :disabled="busy" @click="selected = r.version">回滚</button>
    </article>
    <p v-if="error" class="danger" role="alert">{{ error }}</p>
  </dialog>
</template>
<style scoped>
header,article { display:flex; gap:.75rem; justify-content:space-between; align-items:center; flex-wrap:wrap; }
article { font-size:var(--text-sm); border-top:1px solid var(--color-border-soft); padding:.8rem 0; }
.danger { color:var(--color-danger); }
</style>
