<script setup lang="ts">
import { ChevronDown, RefreshCw, Shuffle, Sparkles } from '@lucide/vue'
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'

import { fetchPosts } from '../api/blog'
import type { HomeWidget, PostBrief } from '../api/types'
import { useToast } from '../composables/useToast'
import { calendarDay } from '../utils/homeWidgets'
import { areaUrl } from '../utils/nav'

const props = defineProps<{
  widgets: HomeWidget[]
  posts: PostBrief[]
  total: number
  inView: boolean
}>()
const toast = useToast()
const phrases = [
  '把今天的云，夹进明天的书里。',
  '一盏灯亮着，夜就有了岸。',
  '风从水面过，替月亮翻了一页。',
  '走慢一些，听听树叶在说什么。',
  '山路绕了个弯，正好遇见晚霞。',
  '窗台留给花，午后留给一封信。',
  '雨停的时候，屋檐还在数着拍子。',
  '远处有灯，近处有茶。',
  '小船不说话，带回满舱星光。',
  '坐一会儿，看光在墙上散步。',
  '把没写完的故事留给下一场雨。',
  '在一行字里，遇见另一座城。',
  '今天也给好奇心留一扇窗。',
  '松针上的露水，收着很小的天。',
  '纸上留点空白，等风来落款。',
  '月色穿过竹帘，落在半页书上。',
]

const collapseKey = 'qingci:home-widgets:collapsed'
const collapsed = ref(false)
const time = ref(new Date())
const day = computed(() => calendarDay(time.value))
const next = ref(0)
const quote = computed(() => phrases[(day.value + next.value) % phrases.length])
const pad = (n: number) => String(n).padStart(2, '0')
const clock = computed(() => pad(time.value.getHours()) + ':' + pad(time.value.getMinutes()))
const today = computed(() => {
  const t = time.value
  return (t.getMonth() + 1) + '月' + t.getDate() + '日 周' + '日一二三四五六'[t.getDay()]
})

function toggle() {
  collapsed.value = !collapsed.value
  try { localStorage.setItem(collapseKey, collapsed.value ? '1' : '0') } catch { /* 只在本页生效 */ }
}

let timer: number | undefined
function tick() {
  window.clearTimeout(timer)
  if (document.hidden || !props.inView || collapsed.value) return
  const now = new Date()
  if (calendarDay(now) !== day.value) next.value = 0
  time.value = now
  if (props.widgets.includes('clock')) {
    timer = window.setTimeout(tick, 60_000 - now.getTime() % 60_000)
  } else if (props.widgets.includes('quote')) {
    timer = window.setTimeout(tick, new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1).getTime() - now.getTime())
  }
}

const loading = ref(false)
let request: AbortController | undefined
async function randomArticle() {
  if (loading.value || !props.total) return
  const index = Math.floor(Math.random() * props.total)
  const controller = new AbortController()
  request = controller
  loading.value = true
  try {
    // 覆盖全部公开文章，命中首页已加载的条目时直接打开。
    const post = props.posts[index] ?? (await fetchPosts({ page: index + 1, page_size: 1 }, controller.signal)).items[0]
    if (controller.signal.aborted) return
    if (!post) {
      toast.error('文章列表已更新，请刷新后再试')
      return
    }
    window.location.assign(areaUrl('blog', '/' + encodeURIComponent(post.slug)))
  } catch {
    if (!controller.signal.aborted) toast.error('暂时无法打开文章，请稍后重试')
  } finally {
    loading.value = false
  }
}

watch([collapsed, () => props.inView, () => props.widgets], tick)
onMounted(() => {
  try { collapsed.value = localStorage.getItem(collapseKey) === '1' } catch { /* 隐私模式 */ }
  tick()
  document.addEventListener('visibilitychange', tick)
})
onUnmounted(() => {
  request?.abort()
  window.clearTimeout(timer)
  document.removeEventListener('visibilitychange', tick)
})
</script>

<template>
  <aside class="widgets" aria-label="首页挂件" :class="{ compact: collapsed }">
    <div v-show="!collapsed" id="home-widget-items" class="widgets__items">
      <time v-if="widgets.includes('clock')" class="widget-clock" :datetime="clock" :aria-label="'当地时间 ' + today + ' ' + clock">
        <svg class="dial" viewBox="0 0 44 44" fill="none" aria-hidden="true">
          <circle cx="22" cy="22" r="20" stroke="currentColor" opacity=".42" />
          <path v-for="n in 12" :key="n" :transform="'rotate(' + n * 30 + ' 22 22)'"
            :d="n % 3 ? 'M22 5v1' : 'M22 4v3'" stroke="currentColor" stroke-linecap="round" />
          <path d="M22 22V13" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"
            :transform="'rotate(' + (time.getHours() * 30 + time.getMinutes() / 2) + ' 22 22)'" />
          <path d="M22 25V9" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"
            :transform="'rotate(' + time.getMinutes() * 6 + ' 22 22)'" />
          <circle cx="22" cy="22" r="2.2" fill="currentColor" />
        </svg>
        <span><strong>{{ clock }}</strong><small>{{ today }}</small></span>
      </time>
      <div v-if="widgets.includes('quote')" class="saying">
        <span class="saying__mark" aria-hidden="true">“</span>
        <span role="status" aria-label="每日一言" aria-atomic="true">
          <span :key="quote" class="saying__text">{{ quote }}</span>
        </span>
        <button type="button" title="换一句" aria-label="换一句" @click="next = (next + 1) % phrases.length">
          <RefreshCw :size="15" aria-hidden="true" />
        </button>
      </div>
      <button v-if="widgets.includes('random')" type="button" class="random-post" :disabled="loading"
        :aria-busy="loading" @click="randomArticle">
        <Shuffle :size="17" aria-hidden="true" />{{ loading ? '挑选中…' : '随机文章' }}
      </button>
    </div>
    <button type="button" class="widget-toggle" :aria-expanded="!collapsed" aria-controls="home-widget-items"
      :aria-label="collapsed ? '展开首页挂件' : '收起首页挂件'" :title="collapsed ? '展开首页挂件' : '收起首页挂件'" @click="toggle">
      <Sparkles v-if="collapsed" :size="17" aria-hidden="true" />
      <ChevronDown v-else :size="17" aria-hidden="true" />
      <span v-if="collapsed">小挂件</span>
    </button>
  </aside>
</template>

<style scoped>
.widgets {
  position: relative;
  align-self: center;
  z-index: 1;
  display: flex;
  align-items: center;
  max-width: calc(100% - 2rem);
  margin: 0 auto 4.9rem;
  padding: .5rem .4rem .5rem 1rem;
  background: linear-gradient(105deg, rgba(40, 39, 45, .78), rgba(11, 13, 24, .78));
  backdrop-filter: blur(16px);
  border: 1px solid var(--color-border-strong);
  border-radius: 1.25rem;
  box-shadow: inset 0 1px 0 var(--color-hairline), 0 8px 32px #0002;
  color: var(--color-text);
  font-size: .875rem;
  line-height: 1.5;
}
.widgets__items, .widget-clock, .saying, .widgets button {
  display: flex;
  align-items: center;
}
.widgets__items { gap: .9rem; min-width: 0; }
.widget-clock { gap: .65rem; flex: none; }
.dial { color: var(--color-accent); width: 2.35rem; }
.widget-clock strong { display: block; font-size: 1.25rem; line-height: 1.2; font-weight: 550; font-variant-numeric: tabular-nums; }
.widget-clock small { font-size: .75rem; color: var(--color-text-secondary); }
.widgets button {
  min-width: 44px;
  min-height: 44px;
  justify-content: center;
  flex: none;
  gap: .45rem;
  color: var(--color-text-secondary);
  padding: 0;
  border: 0;
  border-radius: 1rem;
  background: transparent;
  font: inherit;
  cursor: pointer;
  transition: color .18s, background .18s;
}
.widgets button:is(:hover,:focus-visible) { color: var(--color-accent); background: var(--color-hover); }
.widgets button:focus-visible { outline: 2px solid var(--color-accent); outline-offset: 1px; }
.widgets button:disabled { opacity: .7; cursor: progress; }
.saying { min-width: 0; }
.widget-clock + .saying { padding-left: .9rem; border-left: 1px solid var(--color-hairline); }
.saying__mark { font: 2.15rem/1 Georgia,serif; color: var(--color-accent); margin: .6rem .3rem 0 0; }
.saying__text { display: inline-block; text-wrap: balance; font-family: "Songti SC","Noto Serif CJK SC",serif; letter-spacing: .04em; }
.widgets .random-post { color: var(--color-accent-2); padding: 0 .5rem; }
.compact { padding: 0 .25rem; border-radius: var(--radius-pill); }
.compact .widget-toggle { padding: 0 .65rem; color: var(--color-accent-2); }
@media (prefers-reduced-motion: no-preference) {
  .saying__text { animation: reveal .23s ease-out; }
  .saying button svg { transition: transform .35s; }
  .saying button:hover svg { transform: rotate(100deg); }
}
@keyframes reveal { from { opacity: .35; transform: translateY(3px); } }
@media (max-width: 44rem) {
  .widgets:not(.compact) {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    padding: .5rem .4rem .5rem .8rem;
    gap: .35rem .4rem;
    width: min(21rem, calc(100% - 2rem));
  }
  .widgets:not(.compact):has(.widgets__items > :only-child:not(.saying)) { width: fit-content; }
  .widgets__items { display: contents; }
  .widget-toggle { grid-column: 3; grid-row: 1; }
  .saying { grid-column: 1 / 3; }
  .saying:not(:only-child) {
    grid-column: 1 / -1;
    grid-row: 2;
    padding-top: .3rem;
    border-top: 1px solid var(--color-border);
  }
  .widget-clock + .saying { padding-left: 0; border-left: 0; }
  .saying__mark { display: none; }
  .saying button { margin-left: auto; }
  .dial { width: 1.85rem; }
  .widget-clock { gap: .4rem; }
  .widgets .random-post { justify-self: start; }
  .widget-clock ~ .random-post { justify-self: end; padding-inline: .25rem; }
}
@media (max-width: 23rem) {
  .widget-clock:has(~ .random-post) .dial { display: none; }
}
</style>
