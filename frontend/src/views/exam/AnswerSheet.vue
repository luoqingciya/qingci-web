<script setup lang="ts">
import { computed, ref, watch, nextTick } from 'vue'
import { ArrowRight, Bookmark, Grid2X2, Search, X } from '@lucide/vue'
import type { ExamQuestion, JudgeResult } from '../../api/types'
import { nextInGroup, questionStatus, statusLabel } from './questionState'

const props = defineProps<{
  questions: ExamQuestion[]
  index: number
  marked: Set<number>
  answers: Record<number, string>
  results?: Record<number, JudgeResult>
  failed?: Set<number>
  completed: number
  compact: boolean
}>()
const emit = defineEmits<{ jump: [index: number]; close: [] }>()

const grid = ref<HTMLElement>()
const search = ref<HTMLInputElement>()
const keyword = ref('')
const term = computed(() => keyword.value.trim().toLocaleLowerCase())
const searchHits = computed(() => {
  if (!term.value) return []
  return props.questions.flatMap((q, i) =>
    [q.stem, ...q.options.map(o => o.text)].some(text => text.toLocaleLowerCase().includes(term.value))
      ? [{ i, stem: q.stem }] : [])
})

const cells = computed(() => props.questions.map(({ id }, i) => {
  const status = questionStatus(id, props.answers, props.results, props.failed)
  const marked = props.marked.has(id)
  return { id, i, status, marked, label: `第 ${i + 1} 题，${statusLabel[status]}${marked ? '，已标记' : ''}` }
}))

const groups = computed(() => {
  const positions = (state: keyof typeof statusLabel | 'marked') => cells.value
    .filter(cell => state === 'marked' ? cell.marked : cell.status === state)
    .map(cell => cell.i)
  const list = [
    { label: '未答', items: positions('empty') },
    { label: '标记', items: positions('marked') },
  ]
  if (props.results) {
    list.push({ label: '待提交', items: positions('draft') })
    list.push({ label: '错题', items: positions('wrong') })
  } else if (props.failed?.size) list.push({ label: '保存失败', items: positions('failed') })
  return list.map(g => ({ ...g, target: nextInGroup(g.items, props.index) }))
})

function clearSearch(event: KeyboardEvent) {
  if (!keyword.value) return
  event.preventDefault()
  keyword.value = ''
}
function jump(i?: number) {
  if (i === undefined) return
  keyword.value = ''
  emit('jump', i)
}
function revealCurrent() {
  const el = grid.value
  const current = el?.querySelector<HTMLElement>('[aria-current]')
  if (!current || !el) return
  const top = current.offsetTop
  if (top < el.scrollTop || top + current.offsetHeight > el.scrollTop + el.clientHeight) {
    el.scrollTop = top - (el.clientHeight - current.offsetHeight) / 2
  }
}
watch([() => props.index, term], () => nextTick(revealCurrent), { immediate: true })
defineExpose({ revealCurrent })
</script>

<template>
  <div class="sheet">
    <header>
      <h2><Grid2X2 :size="18" />答题卡</h2>
      <button v-if="compact" type="button" class="close" aria-label="关闭答题卡" @click="emit('close')"><X :size="20"/></button>
      <span v-else class="fraction">{{ results ? '已提交' : '已答' }} <strong>{{ completed }}</strong> / {{ questions.length }}</span>
    </header>
    <progress :value="completed" :max="questions.length" :aria-label="results ? '练习提交进度' : '考试答题进度'"/>
    <slot name="summary" />

    <form v-if="results" class="search" role="search" @submit.prevent="jump(searchHits[0]?.i)">
      <button type="button" aria-label="搜索题目" title="搜索题目" @click="search?.focus()">
        <Search :size="17"/><span class="sr-only">搜索题目</span>
      </button>
      <input v-model="keyword" ref="search" class="search__input" type="search" maxlength="100"
        aria-label="搜索题干或选项" placeholder="搜索题干或选项" @keydown.esc="clearSearch"/>
      <button v-if="keyword" type="button" aria-label="清除搜索" @click="keyword = ''; search?.focus()"><X :size="16"/></button>
    </form>
    <template v-if="term">
      <p role="status" class="matches">{{ searchHits.length ? '找到 ' + searchHits.length + ' 道题' : '没有匹配的题目，请换个关键词' }}</p>
      <ul v-if="searchHits.length" class="search__hits">
        <li v-for="hit in searchHits" :key="hit.i">
          <button type="button" @click="jump(hit.i)"><strong>{{ hit.i+1 }}</strong><span>{{ hit.stem }}</span></button>
        </li>
      </ul>
    </template>
    <template v-else>
      <nav ref="grid" class="dots" aria-label="题目导航">
        <button v-for="cell in cells" :key="cell.id" type="button" class="dot"
          :class="['is-' + cell.status, { 'is-current': cell.i === index }]"
          :aria-current="cell.i === index ? 'step' : undefined"
          :aria-label="cell.label" :title="cell.label" @click="jump(cell.i)">
          {{ cell.i + 1 }}
          <Bookmark v-if="cell.marked" class="flag" :size="13" :stroke-width="1.4" fill="currentColor" aria-hidden="true"/>
        </button>
      </nav>
      <div class="legend">
        <span v-if="results" class="is-correct">正确</span>
        <span v-if="results" class="is-wrong">错误</span>
        <span v-if="results && cells.some(c => c.status === 'manual')" class="is-manual">待评判</span>
        <span v-if="results" class="is-draft">待提交</span>
        <span v-if="!results" class="is-answered">已答</span>
        <span v-if="failed?.size" class="is-failed">保存失败</span>
        <span>未答</span>
      </div>
      <div class="shortcuts" :class="{ practice: results }" role="group" aria-label="快速跳题">
        <button v-for="g in groups" :key="g.label" type="button" :disabled="g.target === undefined"
          :aria-label="'下一题，' + g.label + '，共 ' + g.items.length + ' 题'" :title="'下一题 · ' + g.label" @click="jump(g.target)">
          <span>{{ g.label }}</span><strong>{{ g.items.length }}</strong><ArrowRight v-if="!results" :size="14" aria-hidden="true"/>
        </button>
      </div>
    </template>
    <slot />
  </div>
</template>

<style scoped>
.sr-only { position:absolute; width:1px; height:1px; overflow:hidden; clip-path:inset(50%); }
.sheet { min-width: 0; color: var(--color-text-muted); font-size: var(--text-sm); }
header, h2, .legend, .shortcuts, .search, button { display:flex; align-items:center; }
header { justify-content:space-between; min-height:2rem; }
h2 { font-size: 1rem; color:var(--color-text); gap:.5rem; margin:0; }
h2 svg, strong { color:var(--color-accent); }
strong { font-variant-numeric: tabular-nums; font-weight:600; }
button { min-height:44px; min-width:44px; cursor:pointer; border:0; padding:0; justify-content:center; background:none; border-radius:var(--radius-sm); transition:background .16s,color .16s,border-color .16s; }
button:disabled { cursor:default; }
.fraction strong { font-size:1rem; margin-left:.2rem; }
progress { display:block; width:100%; appearance:none; border:0; border-radius:999px; height:5px; margin:.65rem 0 1.1rem; overflow:hidden; color:var(--color-accent); background:var(--color-surface-strong); }
progress::-webkit-progress-bar { background:var(--color-surface-strong); }
progress::-webkit-progress-value { background:var(--gradient-accent); border-radius:999px; }
progress::-moz-progress-bar { background:var(--gradient-accent); }
.search { background:var(--color-input); border:1px solid var(--color-border); border-radius:var(--radius-sm); margin-bottom:1rem; }
.search:focus-within { border-color:var(--color-accent); }
.search__input { color:var(--color-text); min-width:0; flex:1; background:transparent; border:0; font:inherit; outline:none; padding:0 .3rem 0 0; height:44px; }
.search__input::placeholder { color:var(--color-text-muted); }
.search__input::-webkit-search-cancel-button { display:none; }
.search__hits { list-style:none; margin:0; padding:0; max-height:42dvh; overflow:auto; }
.search__hits button { gap:.7rem; padding:.45rem; width:100%; text-align:left; justify-content:flex-start; }
.search__hits span { display:-webkit-box; -webkit-line-clamp:2; -webkit-box-orient:vertical; overflow:hidden; overflow-wrap:anywhere; }
.dots { position:relative; display:grid; grid-template-columns:repeat(auto-fill,minmax(44px,1fr)); gap:8px; padding:5px; margin:-5px; max-height:min(38dvh,19rem); overflow:auto; scrollbar-width:thin; }
.dot { border:1px solid var(--edge,var(--color-border)); background:var(--fill,var(--color-surface-soft)); color:var(--tone,var(--color-text-muted)); position:relative; font-weight:500; font-variant-numeric:tabular-nums; }
.is-correct,.is-answered { --tone:var(--color-ok); --fill:var(--color-ok-bg); --edge:var(--color-ok-soft); }
.is-wrong,.is-failed { --tone:var(--color-danger); --fill:var(--color-danger-bg); --edge:var(--color-danger-soft); }
.is-draft,.is-manual { --tone:var(--color-accent); --fill:var(--color-accent-soft); --edge:var(--color-accent-border); }
.is-manual { border-style:dashed; }
.dot.is-current { border-color:var(--color-accent); box-shadow:inset 0 0 0 1px var(--color-accent); font-weight:700; }
.dot.is-current.is-empty { color:var(--color-accent); background:var(--color-accent-soft); }
.flag { position:absolute; right:2px; top:-3px; color:var(--color-accent); filter:drop-shadow(0 1px 2px var(--color-bg)); }
.legend { gap:.3rem .9rem; margin:1rem 0; flex-wrap:wrap; }
.legend span { display:flex; align-items:center; gap:.35rem; }
.legend span::before { content:''; width:7px; height:7px; border-radius:50%; background:var(--tone,var(--color-border-strong)); }
.legend .is-manual::before { background:none; border:1px dashed var(--tone); }
.shortcuts { border-block:1px solid var(--color-border); display:grid; grid-template-columns:repeat(auto-fit,minmax(4.5rem,1fr)); gap:.2rem; padding:.35rem 0; }
.shortcuts button { gap:.26rem; }
.shortcuts.practice { grid-template-columns:repeat(4,minmax(0,1fr)); }
.shortcuts.practice button { flex-direction:column-reverse; gap:0; padding:.18rem 0; }
.shortcuts.practice button strong { font-size:1rem; line-height:1.4; color:var(--color-accent); }
.shortcuts strong { color:var(--color-text); }
.shortcuts button:disabled svg { visibility:hidden; }
.shortcuts button:disabled { opacity:.65; }
@media (hover:hover) {
  button:hover:not(:disabled) { background:var(--color-hover); color:var(--color-accent); border-color:var(--color-accent-border); }
}
@media (max-width:56rem) {
  .search__input { font-size:1rem; }
  .dots { max-height:36dvh; }
}
</style>
