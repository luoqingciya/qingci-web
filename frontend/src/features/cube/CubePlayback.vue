<script setup lang="ts">
import { computed } from 'vue'
import { ArrowLeft, Check, ChevronLeft, ChevronRight, Copy, Pause, Play, RotateCcw, RotateCw, SkipBack } from '@lucide/vue'
import { useToast } from '../../composables/useToast'
import { useDialog } from '../../composables/useDialog'
import { colors, describeMove } from './model'
import type { CubeSession } from './useCube'

const { cube } = defineProps<{ cube: CubeSession }>()
const toast = useToast()
const dialog = useDialog()
const next = computed(() => cube.turning || cube.moves[cube.step])
const choices = computed(() => cube.solutions.map((moves, i) => ({
  title: ['推荐', '方案二', '方案三'][i],
  steps: moves.length,
  half: moves.filter(m => m.endsWith('2')).length,
  first: moves[0].replace("'", '′'),
})))
async function choose(index: number) {
  if (index === cube.selected || cube.turning) return
  cube.pause()
  if (cube.step && !await dialog.confirm({
    title: '从头开始新方案？',
    message: '切换会回到最初录入的状态。如果你在跟着转实物，请先按原方案退回开头。',
    confirmText: '切换方案', cancelText: '保留进度',
  })) return
  cube.selectSolution(index)
}

async function copy() {
  try {
    await navigator.clipboard.writeText(cube.moves.join(' '))
    toast.success('已复制复原公式')
  } catch {
    toast.error('复制失败，请允许浏览器访问剪贴板。')
  }
}
</script>

<template>
  <section class="playback" aria-label="复原步骤">
    <header>
      <h2>复原步骤</h2>
      <span>{{ cube.step }} / {{ cube.moves.length }}</span>
      <button class="bare edit" @click="cube.rewind"><ArrowLeft :size="16" />返回填色</button>
    </header>
    <progress :value="cube.step" :max="cube.moves.length" aria-label="已完成步数"></progress>
    <div v-if="choices.length > 1" class="choices" role="group" aria-label="选择复原方案">
      <button v-for="(option, i) in choices" :key="i" class="bare choice" :aria-pressed="i === cube.selected"
        :disabled="!!cube.turning" @click="choose(i)">
        <strong>{{ option.title }} · {{ option.steps }} 步</strong>
        <span>{{ option.first }}<span class="start"> 起手</span> · {{ option.half }} 次半圈</span>
      </button>
    </div>
    <div class="instruction" aria-live="polite">
      <template v-if="next">
        <strong class="badge" :style="{ '--face': colors[next[0]] }">{{ next }}</strong>
        <div>
          <h3><component :is="next.endsWith(&quot;'&quot;) ? RotateCcw : RotateCw" :size="19" />{{ describeMove(next) }}</h3>
          <p>保持白顶绿前，正对要转的面判断方向。</p>
        </div>
      </template>
      <template v-else>
        <strong class="badge"><Check :size="30" /></strong>
        <div><h3>复原完成</h3><p>六个面已归位，共用 {{ cube.moves.length }} 步。</p></div>
      </template>
    </div>
    <div class="controls">
      <button class="button" aria-label="上一步" :disabled="!cube.step || !!cube.turning || cube.playing" @click="cube.advance(-1)">
        <ChevronLeft :size="18" />上一步
      </button>
      <button class="button button--primary" :disabled="!!cube.turning && !cube.playing" @click="cube.togglePlay">
        <Pause v-if="cube.playing" :size="18" /><Play v-else :size="18" />
        {{ cube.playing ? '暂停' : cube.finished ? '重播' : '播放' }}
      </button>
      <button class="button" aria-label="下一步" :disabled="cube.finished || !!cube.turning || cube.playing" @click="cube.advance(1)">
        下一步<ChevronRight :size="18" />
      </button>
    </div>
    <div class="options">
      <button class="bare" :disabled="!cube.step && !cube.playing && !cube.turning" @click="cube.jump(0)"><SkipBack :size="15" />回到开头</button>
      <div role="group" aria-label="播放速度">
        <button v-for="s in [0.5, 1, 1.5, 2]" :key="s" class="bare rate" :aria-pressed="cube.speed === s" @click="cube.speed = s">{{ s }}×</button>
      </div>
    </div>
    <div class="formula">
      <header>
        <h3>复原公式</h3>
        <button class="bare" @click="copy"><Copy :size="15" />复制公式</button>
      </header>
      <ol aria-label="点击记号跳至该步起点">
        <li v-for="(move, i) in cube.moves" :key="i">
          <button class="bare token" :class="{ done: i < cube.step }" :aria-current="i === cube.step ? 'step' : undefined"
            :aria-label="'跳到第 ' + (i+1) + ' 步，' + describeMove(move)" @click="cube.jump(i)">{{ move }}</button>
        </li>
      </ol>
      <p>点记号跳到该步开头。带 ′ 表示逆时针，2 表示半圈。</p>
    </div>
  </section>
</template>

<style scoped>
header,.options,.instruction,.controls,h3,.bare { display:flex; align-items:center; }
header { gap:.7rem; }
header span { color:var(--color-accent); font-variant-numeric:tabular-nums; font-size:.9rem; }
header button { margin-left:auto; }
.bare { gap:.33rem; font-size:.85rem; padding:0 .4rem; }
progress { width:100%; height:4px; display:block; border:0; margin-top:.7rem; border-radius:3px; overflow:hidden; background:var(--color-surface-strong); }
progress::-webkit-progress-bar { background:var(--color-surface-strong); }
progress::-webkit-progress-value { background:var(--gradient-accent); }
progress::-moz-progress-bar { background:var(--gradient-accent); }
.choices { display:flex; gap:.5rem; margin-top:1.1rem; }
.choice { flex:1; flex-direction:column; gap:.25rem; padding:.68rem .1rem; border-color:var(--color-border-soft); }
.choice strong { color:var(--color-text); font-weight:500; }
.choice span { font-size:.74rem; }
.choice[aria-pressed=true] { border-color:var(--color-accent-border); background:var(--color-accent-soft); }
.choice[aria-pressed=true] strong { color:var(--color-accent); }
.choices + .instruction { margin:1.3rem 0; }
.instruction { gap:1rem; margin:1.9rem 0; }
.badge { display:grid; place-items:center; background:var(--face,var(--color-ok)); color:var(--color-bg-deep); font-size:1.8rem; border-radius:var(--radius-md); height:4rem; width:4rem; flex:none; }
h3 { gap:.35rem; font-size:1.03rem; line-height:1.6; margin:0; }
h3 svg { color:var(--color-accent); flex:none; }
p { font-size:.84rem; color:var(--color-text-muted); margin:.42rem 0 0; }
.controls { gap:.65rem; }
.controls .button { min-height:3rem; padding-inline:.8rem; flex:1; white-space:nowrap; }
.controls .button--primary { flex:1.35; }
.options { margin:.65rem 0 1rem; justify-content:space-between; }
.options div { display:flex; }
.rate { min-width:2.7rem; justify-content:center; font-variant-numeric:tabular-nums; }
.rate[aria-pressed=true] { color:var(--color-accent); background:var(--color-accent-soft); }
.formula { border-top:1px solid var(--color-border); padding-top:.6rem; }
.formula h3 { font-weight:500; font-size:.98rem; }
ol { list-style:none; margin:.4rem 0 1rem; padding:0; display:flex; flex-wrap:wrap; gap:.34rem; }
.token { justify-content:center; min-width:2.75rem; font:600 1rem var(--font-mono); background:var(--color-surface-strong); color:var(--color-text); }
.token.done { color:var(--color-text-dim); background:var(--color-input); }
.token[aria-current] { background:var(--gradient-accent); color:var(--color-on-accent); }
@media (max-width:32rem) {
  .choices { gap:.3rem; margin-top:.8rem; }
  .choice { padding:.5rem .05rem; font-size:.79rem; }
  .choice span { font-size:.7rem; }
  .choices + .instruction { margin:.9rem 0; }
  .controls { gap:.38rem; }
  .controls .button { font-size:.84rem; padding-inline:.25rem; gap:0; }
  .instruction { margin:1.15rem 0; gap:.7rem; }
  .badge { width:3.15rem; height:3.15rem; border-radius:var(--radius-sm); font-size:1.48rem; }
  h3 { font-size:.93rem; }
  .options .bare { padding-inline:.12rem; }
  .rate { min-width:2.4rem; }
}
@media (max-width:24rem) {
  .start { display:none; }
}
@media (max-width:22rem) {
  .choice { font-size:.72rem; }
  .choice span { font-size:.68rem; }
  .instruction { gap:.5rem; }
  .instruction h3 { font-size:.83rem; gap:.2rem; }
  .instruction p { display:none; }
}
</style>
