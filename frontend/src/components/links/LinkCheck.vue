<script setup lang="ts">
import { onBeforeUnmount, ref } from 'vue'
import { fetchAdminPosts, fetchAdminPost } from '../../api/blog'
import { checkLinks } from '../../api/links'
import { fetchAdminPortalItems } from '../../api/platform'
import { markdownLinks } from '../../composables/useMarkdown'

const messages: Record<string,string> = {
  moved:'已改址', missing:'未找到公开页面', short:'短链已失效', image:'上传文件不存在', invalid:'地址无效',
}
interface Issue { id:number; title:string; raw:string; reason:string }
const issues = ref<Issue[]>([])
const checked = ref(0)
const skipped = ref(0)
const scanned = ref(0)
const total = ref(0)
const status = ref('尚未检查')
const busy = ref(false)
const found = ref(0)
let controller: AbortController | undefined
onBeforeUnmount(() => controller?.abort())

function issue(item: Issue) {
  found.value++
  if (issues.value.length < 500) issues.value.push(item)
}

async function run() {
  if (busy.value) return
  controller = new AbortController()
  const { signal } = controller
  busy.value = true
  issues.value = []
  found.value = scanned.value = total.value = checked.value = skipped.value = 0
  status.value = '检查中'
  try {
    const services = await fetchAdminPortalItems(signal)
    for (const service of services) {
      if (service.enabled && service.health_status === 'down') {
        issue({id:0, title:service.name, raw:service.url, reason:'导航服务最近一次探测失败'})
      }
    }
    let page = 1
    do {
      const list = await fetchAdminPosts({ page:page++, page_size:30, status:1 }, signal)
      total.value = list.total
      if (!list.items.length) break
      for (const item of list.items) {
        // Keep sequential audit requests under the site's ordinary API budget.
        await new Promise(resolve => window.setTimeout(resolve, 100))
        signal.throwIfAborted()
        const post = await fetchAdminPost(item.id, signal)
        const links = markdownLinks(post.content)
        if (post.cover) links.set(post.cover, '封面')
        const urls = [...links.keys()].filter(url => {
          if (url.length <= 2048) return true
          skipped.value++
          return false
        })
        for (let start = 0; start < urls.length; start += 50) {
          if (start) await new Promise(resolve => window.setTimeout(resolve, 100))
          signal.throwIfAborted()
          const chunk = urls.slice(start, start + 50)
          const result = await checkLinks(post.slug, chunk, signal)
          result.forEach((outcome, i) => {
            const raw = chunk[i]!
            if (outcome === 'external' || outcome === 'skip') skipped.value++
            else {
              checked.value++
              if (messages[outcome]) issue({ id:item.id, title:item.title, raw, reason:links.get(raw) + ' · ' + messages[outcome] })
            }
          })
        }
        scanned.value++
      }
    } while (scanned.value < total.value)
    status.value = '检查完成'
  } catch (err) {
    status.value = signal.aborted ? '已停止' : err instanceof Error ? err.message : '检查未完成'
  } finally { busy.value = false }
}
</script>
<template>
  <section>
    <header>
      <div>
        <h2>站内链接与图片</h2>
        <p>核对已发布文章的页面链接、短链、上传图片和封面，并汇总导航服务最近一次探测结果。</p>
        <p>跳过外站和无法核实的路径。检查不会产生阅读数或消耗短链次数。</p>
      </div>
      <button class="button button--primary" @click="busy ? controller?.abort() : run()">{{ busy ? '停止检查' : '开始检查' }}</button>
    </header>
    <p role="status">{{ status }} · 文章 {{ scanned }} / {{ total }} · 已核对 {{ checked }} · 跳过 {{ skipped }} · 待处理 {{ found }}</p>
    <progress v-if="busy && total" :value="scanned" :max="total" aria-label="文章检查进度" />
    <p v-if="found > issues.length">仅显示前 {{ issues.length }} 项，修正后请重新检查。</p>
    <article v-for="(item,i) in issues" :key="i">
      <div><strong>{{ item.title }}</strong><p>{{ item.raw || '空地址' }}</p></div>
      <span>{{ item.reason }}</span>
      <RouterLink class="button" :to="item.id ? {name:'admin-post-edit',params:{id:item.id}} : {name:'admin-portal'}">
        {{ item.id ? '编辑文章' : '服务管理' }}
      </RouterLink>
    </article>
  </section>
</template>
<style scoped>
header,article { display:flex; align-items:center; justify-content:space-between; flex-wrap:wrap; gap:1rem; padding-block:1.1rem; border-bottom:1px solid var(--color-border-soft); overflow-wrap:anywhere; }
header div,article div { flex:1 1 18rem; min-width:0; }
p { font-size:var(--text-sm); color:var(--color-text-muted); line-height:1.65; margin:.65rem 0; }
h2 { font-size:1.15rem; margin:0; }
progress { width:100%; accent-color:var(--color-accent); }
span { color:var(--color-accent); font-size:var(--text-sm); }
</style>
