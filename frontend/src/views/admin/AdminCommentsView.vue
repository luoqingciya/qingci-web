<script setup lang="ts">
import { onMounted, ref, watch } from 'vue'
import { Check, Filter, RefreshCw, Trash2, X } from '@lucide/vue'
import { deleteComment, fetchQueue, getFilter, moderate, saveFilter, type CommentStatus } from '../../api/engagement'
import AdminTabBar from '../../components/AdminTabBar.vue'
import ContentPage from '../../components/ContentPage.vue'
import PageHeader from '../../components/PageHeader.vue'
import PageState from '../../components/PageState.vue'
import Pagination from '../../components/Pagination.vue'
import { useCommentList } from '../../composables/useCommentList'
import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
import { useToast } from '../../composables/useToast'
import { formatDateTime } from '../../utils/format'
import { areaUrl } from '../../utils/nav'

const states = [{ key:0, label:'待审核' }, { key:1, label:'已通过' }, { key:2, label:'已拒绝' }] as const
const status = ref<CommentStatus>(0)
const toast = useToast()
const dialog = useDialog()
const busy = ref(false)
const { items, page, pages, total, loading, error, load } = useCommentList(
  (page, signal) => fetchQueue(status.value, page, signal),
)
watch(status, () => load(), { immediate:true })
const words = ref('')
const editing = ref(false)
const filterError = ref(false)
const saved = ref('')
async function readRules() {
  filterError.value = false
  editing.value = true
  try { words.value = saved.value = (await getFilter()).words.join('\n') }
  catch { filterError.value = true }
  finally { editing.value = false }
}
async function writeRules() {
  editing.value = true
  try {
    const next = await saveFilter(words.value.split('\n'))
    words.value = saved.value = next.words.join('\n')
    toast.success('过滤词已更新')
  } catch (e) { toast.error(e instanceof Error ? e.message : '保存失败') }
  finally { editing.value = false }
}
onMounted(() => {
  setPageMeta({ title:'留言审核' })
  void readRules()
})
async function act(id:number, decision:1 | 2 | 'delete') {
  if (busy.value) return
  if (decision === 'delete' && !await dialog.confirm({
    title:'永久删除这条留言？', message:'昵称、邮箱和正文都将被删除，无法撤销。', tone:'danger', confirmText:'永久删除',
  })) return
  busy.value = true
  try {
    if (decision === 'delete') await deleteComment(id)
    else await moderate(id, status.value, decision)
    toast.success(decision === 'delete' ? '留言已删除' : decision === 1 ? '留言已通过' : '留言已拒绝')
    await load(page.value)
  } catch (e) {
    toast.error(e instanceof Error ? e.message : '操作失败，请重试')
    await load(page.value)
  } finally { busy.value = false }
}
</script>

<template>
  <ContentPage area="admin">
    <PageHeader title="留言审核">
      <button class="button button--sm" :disabled="busy || loading" @click="load(page)"><RefreshCw :size="15" />刷新</button>
    </PageHeader>
    <details class="rules">
      <summary><Filter :size="16" />留言过滤 <span>{{ saved ? saved.split('\n').length + ' 个过滤词' : '内置规则' }}</span></summary>
      <p>昵称和正文不接受链接、HTML 标签或隐藏字符。每个 IP 最多连续提交 3 次，每 20 秒恢复 1 次。通过过滤后仍需人工审核。</p>
      <button v-if="filterError" class="button" @click="readRules">过滤词加载失败，点击重试</button>
      <form v-else @submit.prevent="writeRules">
        <label>过滤词 · 每行一个，最多 100 个
          <textarea v-model="words" class="field__textarea" :disabled="editing" rows="4" placeholder="忽略大小写和空白，每个词最多 32 个字符。留空只使用内置规则。" />
        </label>
        <button class="button button--primary" :disabled="editing || words === saved">保存过滤词</button>
      </form>
    </details>
    <AdminTabBar class="review-tabs" aria-label="审核状态" role="group">
      <button v-for="tab in states" :key="tab.key" type="button" class="form-tab" :aria-pressed="status === tab.key" :disabled="busy" @click="status = tab.key">
        {{ tab.label }}<span v-if="status === tab.key && !loading && !error">{{ total }}</span>
      </button>
    </AdminTabBar>
    <PageState v-if="loading" kind="loading" title="正在获取留言" />
    <PageState v-else-if="error" kind="error" :title="error" action-label="重试" @action="load(page)" />
    <PageState v-else-if="!total" kind="empty" :title="'暂无' + states[status].label + '的留言'" />
    <template v-else>
      <article v-for="item in items" :key="item.id" class="review">
        <header><strong>{{ item.nickname }}</strong><time :datetime="item.created_at">{{ formatDateTime(item.created_at) }}</time>
          <details><summary>查看邮箱</summary>{{ item.email ?? '无法解密，请检查备份密钥' }}</details>
        </header>
        <p>{{ item.body }}</p>
        <footer>
          <a v-if="item.visible" :href="areaUrl('blog', '/' + encodeURIComponent(item.slug))" target="_blank" rel="noopener">{{ item.title }} ↗</a>
          <span v-else>{{ item.title }} · 文章未公开</span>
          <div class="buttons">
            <button class="button button--sm danger" aria-label="删除留言" :disabled="busy" @click="act(item.id, 'delete')"><Trash2 :size="16" /></button>
            <button v-if="status !== 2" class="button button--sm" :disabled="busy" @click="act(item.id, 2)"><X :size="16" />{{ status === 1 ? '撤下' : '拒绝' }}</button>
            <button v-if="status !== 1" class="button button--sm button--primary" :disabled="busy" @click="act(item.id, 1)"><Check :size="16" />通过</button>
          </div>
        </footer>
      </article>
      <Pagination :page="page" :total-pages="pages" @change="load" />
    </template>
  </ContentPage>
</template>

<style scoped>
.rules, .review { background:var(--color-surface); border:1px solid var(--color-border-soft); border-radius:var(--radius-lg); padding:1.15rem 1.3rem; margin-bottom:1rem; overflow-wrap:anywhere; }
.rules { padding-block:.4rem; margin-bottom:1.4rem; }
.rules summary, header, footer, .buttons { display:flex; gap:.7rem; align-items:center; flex-wrap:wrap; }
summary { cursor:pointer; }
.rules summary { min-height:44px; font-size:var(--text-sm); }
.rules summary::after { content:'+'; margin-left:auto; }
.rules[open] summary::after { content:'−'; }
form { display:grid; gap:1rem; padding-bottom:.7rem; }
form button { justify-self:end; }
textarea { margin-top:.65rem; }
header, footer, .rules p, .rules span { color:var(--color-text-muted); font-size:var(--text-sm); }
header strong { color:var(--color-text); font-size:1rem; }
header details { margin-left:auto; }
.review p { white-space:pre-wrap; line-height:1.8; margin:1rem 0 1.25rem; }
footer { justify-content:space-between; padding-top:.85rem; border-top:1px solid var(--color-border-soft); }
footer a { color:var(--color-accent); }
.buttons { margin-left:auto; }
.buttons button { min-width:44px; min-height:44px; }
.danger { color:var(--color-danger); }
@media(max-width:40rem) {
  .form-tabs.review-tabs { grid-template-columns:repeat(3,minmax(0,1fr)); }
  .review,.rules { padding-inline:1rem; }
  .buttons { gap:.45rem; }
}
</style>
