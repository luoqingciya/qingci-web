<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { ArrowLeft, ArrowRight, Bookmark, BookOpen, ClipboardPenLine, Grid2X2 } from '@lucide/vue'
import AdminHorizon from '../../components/AdminHorizon.vue'
import type { ExamQuestion, JudgeResult, TakeInfo } from '../../api/types'
import AnswerSheet from './AnswerSheet.vue'
import QuestionOptions from './QuestionOptions.vue'
import { optionsFor } from './questionState'

const props = defineProps<{
  info: TakeInfo
  questions: ExamQuestion[]
  index: number
  marked: Set<number>
  answers: Record<number, string>
  results?: Record<number, JudgeResult>
  failed?: Set<number>
  completed: number
  busy: boolean
}>()
const emit = defineEmits<{
  jump: [index: number]
  mark: [id: number]
  answer: [value: string]
}>()

const current = computed(() => props.questions[props.index]!)
const options = computed(() => optionsFor(current.value))
const result = computed(() => props.results?.[current.value.id])
const markedNow = computed(() => props.marked.has(current.value.id))
const draft = computed({
  get: () => props.answers[current.value.id] ?? '',
  set: (value: string) => emit('answer', value),
})
const selected = computed(() => draft.value ? draft.value.split(',') : [])
function pick(key: string) {
  if (result.value || props.busy) return
  if (current.value.type !== 2) draft.value = key
  else {
    const keys = new Set(selected.value)
    if (keys.has(key)) keys.delete(key)
    else keys.add(key)
    draft.value = options.value.filter(o => keys.has(o.key)).map(o => o.key).join(',')
  }
}

const media = window.matchMedia('(max-width: 56rem)')
const compact = ref(media.matches)
const question = ref<HTMLElement>()
const sheet = ref<InstanceType<typeof AnswerSheet>>()
const container = ref<HTMLElement>()
const open = ref(false)
function closeSheet() {
  if (container.value instanceof HTMLDialogElement) container.value.close()
  open.value = false
}
function openSheet() {
  if (!(container.value instanceof HTMLDialogElement) || props.busy) return
  container.value.showModal()
  open.value = true
  sheet.value?.revealCurrent()
}
function onResize() {
  closeSheet()
  compact.value = media.matches
}
onMounted(() => media.addEventListener('change', onResize))
onUnmounted(() => media.removeEventListener('change', onResize))

function focusQuestion() {
  const el = question.value
  if (!el) return
  el.focus({ preventScroll: true })
  const top = el.getBoundingClientRect().top
  if (top < (compact.value || !props.results ? 64 : 0) || top > window.innerHeight * .55) el.scrollIntoView({ block: 'start' })
}
watch(() => props.index, focusQuestion, { flush: 'post' })
watch(() => props.busy, busy => { if (busy && open.value) closeSheet() })
watch(result, (value, old) => {
  if (!value && old) void nextTick(focusQuestion)
})
const resume = computed(() => {
  if (!props.results || props.index !== props.questions.length - 1 || !result.value) return -1
  return props.questions.findIndex(q => !props.results?.[q.id])
})

function jump(i: number) {
  if (props.busy || i < 0 || i >= props.questions.length) return
  closeSheet()
  if (i === props.index) void nextTick(focusQuestion)
  else emit('jump', i)
}

function onKey(event: KeyboardEvent) {
  if (event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey ||
    event.isComposing || event.repeat || (event.target instanceof HTMLElement &&
    event.target.closest('input, textarea, select, [contenteditable]'))) return
  if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
    event.preventDefault()
    jump(props.index + (event.key === 'ArrowLeft' ? -1 : 1))
  }
}
</script>

<template>
  <div class="workspace" :class="{ training: !!results }">
    <div class="reading">
      <header class="heading">
        <AdminHorizon />
        <div class="heading__text">
          <p><BookOpen v-if="results" :size="16"/><ClipboardPenLine v-else :size="16"/>
            {{ results ? '刷题练习' : '正式考试' }}<span>·</span>{{ questions.length }} 题<span>·</span>{{ info.total_score }} 分</p>
          <h1>{{ info.title }}</h1>
        </div>
      </header>
      <div class="tools">
        <slot name="tools"/>
        <button type="button" class="sheet-trigger" :disabled="busy" @click="openSheet"
          aria-haspopup="dialog" :aria-expanded="open">
          <Grid2X2 :size="16"/>答题卡 <span>{{ completed }}/{{ questions.length }}</span>
        </button>
      </div>
      <slot name="notice"/>
      <main class="question" ref="question" tabindex="-1" aria-labelledby="question-title"
        :aria-busy="busy" @keydown="onKey">
        <div class="meta">
          <span class="number">{{ String(index+1).padStart(2,'0') }}</span>
          <span class="type">{{ current.type_label }}{{ current.type_label.endsWith('题') ? '' : '题' }}</span>
          <span>{{ current.score }} 分</span>
          <button class="mark" type="button" :aria-pressed="markedNow" @click="emit('mark',current.id)" :disabled="busy">
            <Bookmark :size="17" :fill="markedNow ? 'currentColor' : 'none'"/>
            {{ markedNow ? '已标记' : '标记' }}
          </button>
        </div>
        <div class="prompt" :key="current.id">
          <h2 id="question-title" class="card__stem">{{ current.stem }}</h2>
          <QuestionOptions v-if="options.length" :type="current.type" :options="options" :selected="selected"
            :disabled="!!result || busy" :solution="result?.answer" @pick="pick" />
          <textarea v-else v-model="draft" class="input" :class="{ code: current.type === 5 }"
            :rows="current.type === 5 ? 10 : current.type === 6 ? 6 : 3"
            :disabled="!!result || busy" :spellcheck="current.type === 5 ? false : undefined"
            :placeholder="current.type === 5 ? '在此输入代码' : '请输入作答'" aria-label="作答内容"/>
        </div>
        <slot name="feedback"/>
        <div class="question-actions">
          <button class="button prev" type="button" :disabled="busy || index === 0" @click="jump(index - 1)"
            aria-keyshortcuts="ArrowLeft"><ArrowLeft :size="16"/>上一题</button>
          <slot v-if="results" name="action"/>
          <button v-if="resume >= 0" class="button button--primary next" type="button" @click="jump(resume)">
            继续练习<ArrowRight :size="16"/>
          </button>
          <button v-else class="button next" :class="{ 'button--primary': (result || !results) && index+1 < questions.length }"
            type="button" :disabled="busy || index+1 >= questions.length" @click="jump(index + 1)"
            aria-keyshortcuts="ArrowRight">下一题<ArrowRight :size="16"/></button>
          <slot v-if="!results" name="action"/>
        </div>
      </main>
    </div>
    <component :is="compact ? 'dialog' : 'aside'" ref="container" class="rail" aria-label="答题卡"
      @close="open = false" @click.self="compact && closeSheet()">
      <AnswerSheet ref="sheet" :questions="questions" :answers="answers" :index="index" :results="results"
        :marked="marked" :failed="failed" :completed="completed" :compact="compact" :inert="busy"
        @close="closeSheet" @jump="jump">
        <template #summary><slot name="summary"/></template>
        <slot name="extra" :close="closeSheet"/>
      </AnswerSheet>
    </component>
  </div>
</template>

<style scoped>
.workspace {
  --gutter:clamp(1.35rem, 3.3vw, 2.35rem);
  display:grid;
  grid-template-columns:minmax(0,1fr) 19rem;
  background:var(--color-canvas);
  border:1px solid var(--color-border);
  border-radius:var(--radius-xl);
  box-shadow:var(--shadow-canvas);
}
.reading { min-width:0; }
.heading {
  position:relative;
  display:flex;
  align-items:center;
  isolation:isolate;
  overflow:hidden;
  border-radius:var(--radius-xl) 0 0;
  padding:1.55rem var(--gutter);
  background:linear-gradient(105deg,var(--color-surface-strong),var(--color-canvas));
  border-bottom:1px solid var(--color-border-soft);
}
.horizon { position:absolute; right:0; bottom:0; width:63%; z-index:-1; mask-image:linear-gradient(90deg, transparent, #000 60%); }
.heading__text { min-width:0; max-width:66%; }
.heading p, h1, .card__stem { margin:0; }
.heading p, .meta, .mark, .sheet-trigger, .tools { display:flex; align-items:center; gap:.55rem; }
.heading p { color:var(--color-accent); font-size:var(--text-sm); flex-wrap:wrap; }
.heading p span { opacity:.6; }
h1 { margin-top:.38rem; font-size:clamp(1.2rem,2.1vw,1.55rem); line-height:1.45; text-wrap:balance; overflow-wrap:anywhere; }
.rail { min-width:0; }
aside.rail {
  position:sticky;
  top:1.25rem;
  align-self:start;
  max-height:calc(100dvh - 2.5rem);
  overflow-y:auto;
  padding:1.65rem 1.45rem;
  scrollbar-width:thin;
}
.workspace::before {
  content:'';
  grid-column:2; grid-row:1;
  border-left:1px solid var(--color-border);
  background:var(--color-surface);
  border-radius:0 var(--radius-xl) var(--radius-xl) 0;
}
.reading, aside.rail { grid-row:1; }
.reading { grid-column:1; }
aside.rail { grid-column:2; }
.tools {
  justify-content:space-between; gap:.4rem; padding:0 var(--gutter); min-height:3rem;
  border-bottom:1px solid var(--color-border-soft);
}
.training .tools,.sheet-trigger { display:none; }
.question { padding:1.35rem var(--gutter) 1.9rem; scroll-margin-top:1rem; outline:none; }
.meta { gap:.8rem; font-size:var(--text-sm); color:var(--color-text-muted); }
.number { font-variant-numeric:tabular-nums; font-size:1.75rem; line-height:1.15; font-weight:650; color:var(--color-accent); }
.type { border-left:1px solid var(--color-border-strong); padding-left:.85rem; line-height:1.25; color:var(--color-text); font-weight:500; }
.mark,.sheet-trigger {
  min-height:44px;
  border:0;
  border-radius:var(--radius-sm);
  background:transparent;
  padding:.35rem .58rem;
  color:var(--color-text-muted);
  font-size:var(--text-sm);
  cursor:pointer;
  margin-left:auto;
}
.mark { margin-right:-.55rem; gap:.3rem; }
.mark[aria-pressed="true"], .mark:hover, .sheet-trigger { background:var(--color-accent-soft); color:var(--color-accent); }
.card__stem {
  margin:.7rem 0 1.25rem;
  font-weight:550;
  font-size:1.14rem;
  line-height:1.78;
  white-space:pre-wrap;
  overflow-wrap:anywhere;
}
.input { width:100%; resize:vertical; min-height:6rem; line-height:1.75; padding:1rem; font-size:1rem; }
.code { font-family:var(--font-mono); tab-size:4; }
.question-actions {
  display:flex; gap:.7rem; align-items:center;
  border-top:1px solid var(--color-border);
  margin-top:1.55rem; padding-top:1.25rem;
}
.question-actions :deep(.button) { min-height:2.75rem; min-width:5.5rem; }
.question-actions .prev { margin-right:auto; }
@media(min-width:56.01rem) {
  .tools { position:sticky; top:0; z-index:2; background:var(--color-surface); }
  .workspace:not(.training) .question { scroll-margin-top:3.5rem; }
}
@media (prefers-reduced-motion:no-preference) {
  .prompt { animation:arrive .2s var(--ease-out); }
  @keyframes arrive { from { opacity:.45; transform:translateY(4px); } }
}
@media(max-width:56rem) {
  .workspace { display:block; --gutter:clamp(.85rem, 4vw, 1.5rem); }
  .workspace::before { display:none; }
  .heading { border-radius:var(--radius-lg) var(--radius-lg) 0 0; padding-block:1rem; }
  .heading__text { max-width:78%; }
  .horizon { width:min(68%,24rem); right:-5%; opacity:.8; mask-image:linear-gradient(90deg,transparent 25%,#000 65%); }
  .heading p { gap:.38rem; }
  .tools, .training .tools { display:flex; position:sticky; top:0; background:var(--color-surface); z-index:2; padding-block:.35rem; flex-wrap:wrap; }
  .sheet-trigger { display:flex; gap:.32rem; }
  .sheet-trigger span { font-variant-numeric:tabular-nums; }
  .question { padding-block:.85rem 1.3rem; scroll-margin-top:4rem; }
  .card__stem { font-size:1.05rem; line-height:1.68; margin:.45rem 0 1rem; }
  .number { font-size:1.45rem; }
  .meta { gap:.65rem; }
  .question-actions {
    position:fixed; z-index:var(--z-nav); inset:auto 0 0; margin:0;
    padding:.6rem .65rem calc(.6rem + env(safe-area-inset-bottom));
    background:var(--color-surface);
    box-shadow:0 -8px 18px #0002;
    display:grid; grid-template-columns:1fr 1.18fr 1fr; gap:.45rem;
  }
  .question-actions :deep(.button) { padding-inline:.15rem; margin:0; width:100%; min-width:0; }
  .question :deep(:is(.option, textarea, button)) { scroll-margin-block:4.25rem 6rem; }
  dialog.rail {
    margin:auto auto 0; width:min(100%,30rem); max-width:100%;
    max-height:86dvh; overscroll-behavior:contain; padding:0;
    background:var(--color-surface); color:inherit; border:1px solid var(--color-border);
    border-radius:var(--radius-lg) var(--radius-lg) 0 0;
  }
  dialog.rail::backdrop { background:rgba(3,4,8,.65); }
  dialog.rail :deep(.sheet) { padding:.8rem 1.1rem calc(1.3rem + env(safe-area-inset-bottom)); }
  :global(body:has(dialog.rail[open])) { overflow:hidden; }
}
@media(max-width:25rem) {
  .question-actions :deep(svg) { display:none; }
  .tools { padding-inline:.5rem; }
  .sheet-trigger { padding-inline:.38rem; }
  .heading__text { max-width:89%; }
  .horizon { opacity:.45; }
}
</style>
