<script setup lang="ts">
import Pagination from '../Pagination.vue'
import { useFormGuard } from '../../composables/useFormGuard'
import { computed, onMounted, reactive, ref } from 'vue'
import { Link2 } from '@lucide/vue'
import { createShortLink, updateShortLink, deleteShortLink, fetchShortLinkPage, type ShortLink } from '../../api/platform'
import { publicUrl } from '../../utils/nav'
import { formatDateTime } from '../../utils/format'
import { useDialog } from '../../composables/useDialog'
import { useToast } from '../../composables/useToast'
import ShareLink from '../ShareLink.vue'
import DateTimeField from '../DateTimeField.vue'
import ToolScene from '../ToolScene.vue'
import PageState from '../PageState.vue'

const toast = useToast()
const dialog = useDialog()
const submitting = ref(false)
const loading = ref(true)
const error = ref('')
const links = ref<ShortLink[]>([])
const empty = { target_url: '', code: '', title: '', max_clicks: '', expiry: '' }
const linkForm = reactive({ ...empty })
const page = ref(1)
const size = 20
const total = ref(0)
const pages = computed(() => Math.max(1, Math.ceil(total.value / size)))
let pending = 0
useFormGuard(computed(() => Object.values(linkForm).some(Boolean)), submitting, true)

async function load(next = page.value): Promise<void> {
  const revision = ++pending
  error.value = ''
  loading.value = true
  try {
    const data = await fetchShortLinkPage(next, size)
    if (revision !== pending) return
    total.value = data.total
    if (next > pages.value) return load(pages.value)
    links.value = data.items
    page.value = next
  } catch (err) {
    if (revision === pending) error.value = err instanceof Error ? err.message : '无法读取短链'
  } finally {
    if (revision === pending) loading.value = false
  }
}
onMounted(() => load())

async function submit(change: () => Promise<void>) {
  if (submitting.value) return
  submitting.value = true
  try {
    await change()
    await load()
  } catch (err) { toast.error(err instanceof Error ? err.message : '保存失败') }
  finally { submitting.value = false }
}

function addLink() {
  return submit(async () => {
    await createShortLink({
      code: linkForm.code.trim() || undefined, title: linkForm.title.trim(),
      target_url: linkForm.target_url.trim(), max_clicks: Number(linkForm.max_clicks) || null,
      expires_at: linkForm.expiry ? new Date(linkForm.expiry).toISOString() : null,
    })
    page.value = 1
    Object.assign(linkForm, empty)
    toast.success('短链接已创建')
  })
}
function toggle(item: ShortLink) {
  return submit(async () => { await updateShortLink(item.id, { enabled: !item.enabled }) })
}
async function removeLink(id: number) {
  if (await dialog.confirm({ title: '删除短链？', message: '短链和访问统计将一并删除。', confirmText: '删除', tone: 'danger' })) {
    await submit(async () => { await deleteShortLink(id) })
  }
}
</script>
<template>
  <PageState v-if="error" kind="error" :title="error" action-label="重试" @action="load()" />
  <PageState v-else-if="loading" kind="loading" title="正在加载短链接" />
  <section class="tool-section">
    <form class="tool-form" @submit.prevent="addLink()" :aria-busy="submitting">
      <header class="tool-intro">
        <ToolScene scene="links" />
        <h2>新建短链接</h2>
        <p dir="ltr">{{ publicUrl('/go/') }}{{ linkForm.code.trim() || '…' }}</p>
      </header>
      <div class="tool-fields">
        <label class="wide">目标地址（必填）<input v-model="linkForm.target_url" class="input" type="url" required placeholder="https://example.com" /></label>
        <label>自定义短码<input v-model="linkForm.code" class="input" placeholder="留空自动生成" /></label>
        <label>备注标题<input v-model="linkForm.title" class="input" placeholder="选填" /></label>
        <label>访问次数上限<input v-model.number="linkForm.max_clicks" class="input" type="number" min="1" max="2147483647" placeholder="不限" /></label>
        <div>
          <label for="shortlink-expiry">到期时间</label>
          <DateTimeField id="shortlink-expiry" v-model="linkForm.expiry" placeholder="不限" />
        </div>
        <button class="button button--primary" type="submit" :disabled="submitting">{{ submitting ? '创建中…' : '创建短链' }}</button>
      </div>
    </form>
    <table v-if="links.length" class="data-table manage-list">
      <thead><tr><th>短链</th><th>目标地址</th><th>点击</th><th>操作</th></tr></thead>
      <tbody>
        <tr v-for="l in links" :key="l.id">
          <td data-label="短链" class="tool-link">
            <ShareLink :url="publicUrl(l.short_path)" :display="l.short_path" :label="`短链 · ${l.title || l.code}`" />
          </td>
          <td data-label="目标地址" class="break-all muted">{{ l.target_url }}<small v-if="l.expires_at">{{ formatDateTime(l.expires_at) }} 到期</small></td>
          <td data-label="点击"><RouterLink class="link" :to="{query:{tab:'stats',code:l.code}}">{{ l.clicks }}</RouterLink>{{ l.max_clicks ? ` / ${l.max_clicks}` : '' }}</td>
          <td data-label="操作" class="actions-cell">
            <button class="link-btn" type="button" :disabled="submitting" @click="toggle(l)">{{ l.enabled ? '停用' : '启用' }}</button>
            <button :disabled="submitting" class="link-btn link-btn--danger" type="button" @click="removeLink(l.id)">删除</button>
          </td>
        </tr>
      </tbody>
    </table>
    <p v-else-if="!loading && !error" class="tool-empty">
      <Link2 :size="18" aria-hidden="true" />创建后可在这里复制短链接、查看点击次数。
    </p>
    <Pagination v-if="pages > 1" :page="page" :total-pages="pages" @change="load($event)" />
  </section>

</template>
<style scoped src="./tools.css"></style>
<style scoped>
.link-btn { min-height:44px; min-width:44px; }
small { display:block; color:var(--color-text-muted); }
</style>
