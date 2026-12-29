<script setup lang="ts">
import { onMounted, reactive, ref } from 'vue'
import { MessagesSquare, Send } from '@lucide/vue'
import { fetchComments, sendComment } from '../api/engagement'
import { useCommentList } from '../composables/useCommentList'
import { formatDateTime } from '../utils/format'
import Pagination from './Pagination.vue'

const props = defineProps<{ postId: number }>()
const { items, page, pages, total, loading, error, load } = useCommentList(
  (page, signal) => fetchComments(props.postId, page, signal),
)
onMounted(() => load())
const draft = reactive({ nickname: '', email: '', body: '', website: '' })
const busy = ref(false)
const problem = ref('')
const receipt = ref(false)
async function submit() {
  if (busy.value) return
  busy.value = true
  problem.value = ''
  receipt.value = false
  try {
    await sendComment({ post_id: props.postId, ...draft })
    Object.assign(draft, { nickname: '', email: '', body: '', website: '' })
    receipt.value = true
  } catch (err) {
    problem.value = err instanceof Error ? err.message : '提交失败，请稍后重试'
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <section id="comments" class="comments" aria-labelledby="comment-title">
    <h2 id="comment-title"><MessagesSquare :size="21" aria-hidden="true" />文章留言 <small v-if="!loading && !error">{{ total }}</small></h2>
    <form @submit.prevent="submit" @input="receipt = false; problem = ''">
      <div class="identity">
        <label>昵称<input v-model="draft.nickname" class="field__input" required maxlength="32" autocomplete="nickname" placeholder="公开显示的名字" :disabled="busy" /></label>
        <label>邮箱<input v-model="draft.email" class="field__input" required maxlength="254" type="email" autocomplete="email" aria-describedby="email-note" placeholder="仅管理员可见" :disabled="busy" /></label>
      </div>
      <input v-model="draft.website" type="hidden" name="website" autocomplete="off" />
      <label>留言内容<textarea v-model="draft.body" required maxlength="1000" rows="4" class="field__textarea" placeholder="分享你的想法，请勿留下链接或个人信息。" :disabled="busy" /></label>
      <div class="actions">
        <span id="email-note">邮箱不公开。留言经人工审核后显示。</span>
        <span>{{ draft.body.length }} / 1000</span>
        <button class="button button--primary" :disabled="busy"><Send :size="16" aria-hidden="true" />{{ busy ? '提交中…' : '提交留言' }}</button>
      </div>
      <p v-if="problem" role="alert">{{ problem }}</p>
      <p v-if="receipt" role="status" class="receipt">留言已收到，正在等待审核。请勿重复提交。</p>
    </form>
    <p v-if="loading" role="status">正在加载留言…</p>
    <p v-else-if="error" role="alert">{{ error }} <button class="button button--sm" @click="load(page)">重试</button></p>
    <p v-else-if="!total" class="empty">暂无公开留言，欢迎分享你的看法。</p>
    <template v-else>
      <div v-for="entry in items" :key="entry.id" class="comment">
        <strong>{{ entry.nickname }}</strong>
        <time :datetime="entry.created_at">{{ formatDateTime(entry.created_at) }}</time>
        <p>{{ entry.body }}</p>
      </div>
      <Pagination :page="page" :total-pages="pages" @change="load" />
    </template>
  </section>
</template>

<style scoped>
.comments { margin-block:2.4rem; border-top:1px solid var(--color-border); padding-top:1.6rem; scroll-margin-top:6rem; }
h2, .actions { display:flex; flex-wrap:wrap; align-items:center; gap:.7rem; }
h2 { font-size:1.25rem; margin:0 0 1.2rem; }
h2 svg, strong, .receipt { color:var(--color-accent); }
form, label, .identity { display:grid; gap:1rem; }
.identity { grid-template-columns:repeat(2,minmax(0,1fr)); }
label { font-size:.9rem; gap:.45rem; min-width:0; }
form input, form textarea { font-size:1rem; min-height:44px; }
.actions, time, small, .empty { color:var(--color-text-muted); font-size:.83rem; }
.actions span:first-child { margin-right:auto; }
.actions button { min-height:44px; }
.comment, .empty { margin:1.35rem 0 0; padding-top:1.25rem; border-top:1px solid var(--color-border-soft); overflow-wrap:anywhere; }
time { margin-left:.8rem; }
p { margin:0; line-height:1.75; white-space:pre-wrap; }
.comment p { margin-top:.5rem; }
[role=alert] { color:var(--color-danger); }
@media (max-width:38rem) { .identity { grid-template-columns:1fr; } .actions span:first-child { flex-basis:100%; } .actions button { margin-left:auto; } }
</style>
