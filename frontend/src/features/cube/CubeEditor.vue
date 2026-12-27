<script setup lang="ts">
import { computed, ref } from 'vue'
import { ArrowRight, Check, Eraser, LoaderCircle, Redo2, Undo2 } from '@lucide/vue'
import { FACES, SOLVED } from './logic'
import { blank, colors, demo, faceOrder, faces, palette, stickerName } from './model'
import type { CubeSession } from './useCube'

const { cube } = defineProps<{ cube: CubeSession }>()
const editor = ref<HTMLElement>()
const start = computed(() => FACES.indexOf(cube.face) * 9)
const current = computed(() => faces[cube.face])
const excess = computed(() => palette.filter(f => cube.counts[f] > 9))
// 手机端的警告在格子上方，松手后再更新，避免画笔下的网格移位。
const notice = computed<{ kind: string; text: string }>(previous => {
  if (cube.draft && previous) return previous
  if (excess.value.length) {
    const extra = excess.value.map(f => faces[f].color + '色多了 ' + (cube.counts[f] - 9) + ' 格')
    return { kind: 'warning', text: extra.join('，') + '，每色应有 9 格。' }
  }
  if (cube.error) return { kind: 'warning', text: cube.error }
  if (cube.input === SOLVED) return { kind: 'success', text: '六面已复原。可以随机打乱，再试一次。' }
  return { kind: 'hint', text: '选色后按住拖动连涂，单点同色格擦除。' }
})
function clearColors() {
  cube.edit(blank, true)
  if (window.matchMedia('(max-width: 56rem)').matches) {
    editor.value?.scrollIntoView({ block: 'nearest' })
  }
}
function nextFace() {
  const i = faceOrder.indexOf(cube.face)
  for (let n = 1; n <= 6; n++) {
    const f = faceOrder[(i + n) % 6]
    const at = FACES.indexOf(f) * 9
    if (cube.input.slice(at, at + 9).includes('?')) {
      cube.face = f
      return
    }
  }
}
</script>

<template>
  <section ref="editor" class="editor" aria-label="魔方录入">
    <header>
      <h2>六面填色</h2>
      <span class="status" aria-live="polite">{{ cube.input === demo ? '示例魔方' : cube.remaining ? '还剩 ' + cube.remaining + ' 格' : '已填满' }}</span>
      <button class="bare icon" title="撤销" aria-label="撤销" :disabled="!cube.undoStack.length || cube.computing" @click="cube.history(true)"><Undo2 :size="17" /></button>
      <button class="bare icon" title="重做" aria-label="重做" :disabled="!cube.redoStack.length || cube.computing" @click="cube.history(false)"><Redo2 :size="17" /></button>
    </header>
    <div class="faces" role="group" aria-label="选择要录入的面">
      <button v-for="f in faceOrder" :key="f" class="bare side" :aria-pressed="cube.face === f"
        :aria-label="faces[f].side + '面，' + faces[f].color + '色中心'" @click="cube.face = f">
        <span class="mini" aria-hidden="true">
          <i v-for="n in 9" :key="n" :style="{ background: colors[cube.input[FACES.indexOf(f) * 9 + n - 1]] }" />
        </span>
        {{ faces[f].side }}面
      </button>
    </div>
    <div class="orientation">
      <span>正对<b :style="{color: colors[cube.face]}">{{ current.color }}色</b>中心，<b :style="{color: colors[current.top]}">{{ faces[current.top].color }}色</b>中心朝上</span>
      <button v-if="cube.remaining && !cube.input.slice(start, start + 9).includes('?')" class="bare next" @click="nextFace">下一面 <ArrowRight :size="14" /></button>
    </div>
    <div class="paint">
      <div class="stickers" data-paint role="group" :aria-label="current.side + '面填色'">
        <button v-for="n in 9" :key="n" class="sticker" :class="{empty: cube.input[start+n-1] === '?'}"
          :disabled="n === 5 || cube.computing" :data-sticker="start+n-1"
          :aria-label="current.side + '面第' + n + '格，' + stickerName(cube.input[start+n-1]) + (n === 5 ? '，固定中心' : '')"
          :style="{ '--tile': colors[cube.input[start+n-1]] }" @click="!$event.detail && cube.paint(start+n-1)">
          <span v-if="n === 5">{{ cube.face }}</span>
        </button>
      </div>
      <div class="palette" role="group" aria-label="选择画笔颜色">
        <button v-for="f in palette" :key="f" class="bare swatch" :class="{ excess: cube.counts[f] > 9 }"
          :aria-label="faces[f].color + '色，已填 ' + cube.counts[f] + ' 格'" :aria-pressed="cube.brush === f"
          :style="{ '--tile': colors[f] }" @click="cube.brush = f">
          <i><Check v-if="f === cube.brush" :size="18" :stroke-width="3" /></i>
          <span>{{ faces[f].color }}</span><small>{{ cube.counts[f] }}</small>
        </button>
      </div>
    </div>
    <p :class="notice.kind" :role="notice.kind === 'warning' ? 'alert' : 'status'">{{ notice.text }}</p>
    <div class="actions">
      <button v-if="cube.computing" class="button" @click="cube.cancel">取消</button>
      <button v-else class="button" :disabled="cube.input === blank" @click="clearColors">
        <Eraser :size="16" />{{ cube.input === demo ? '录入实物' : '清空颜色' }}
      </button>
      <button class="button button--primary" :disabled="cube.computing || !!cube.remaining || !!excess.length || cube.input === SOLVED"
        :aria-busy="cube.computing" @click="cube.solve">
        <template v-if="cube.computing"><LoaderCircle :size="18" class="spin" />正在计算…</template>
        <template v-else>生成复原步骤 <ArrowRight :size="18" /></template>
      </button>
    </div>
  </section>
</template>

<style scoped>
.editor { display:flex; flex-direction:column; }
header, .orientation, .actions { display:flex; align-items:center; }
.status { font-size:.8rem; margin:0 auto 0 .8rem; color:var(--color-text-muted); font-variant-numeric:tabular-nums; }
.faces { display:grid; grid-template-columns:repeat(6,minmax(0,1fr)); gap:.4rem; margin-top:1rem; }
.side { display:grid; place-items:center; gap:.32rem; font-size:.8rem; padding:.6rem 0; border:1px solid transparent; }
.side[aria-pressed=true] { color:var(--color-accent); border-color:var(--color-accent-border); background:var(--color-accent-soft); }
.mini { width:1.7rem; aspect-ratio:1; display:grid; grid-template-columns:repeat(3,1fr); gap:1.5px; }
.mini i { border-radius:20%; }
.orientation { justify-content:space-between; min-height:3.8rem; font-size:.89rem; color:var(--color-text-secondary); }
.orientation b { margin-inline:.15rem; font-weight:600; }
.next { display:flex; gap:.15rem; align-items:center; font-size:.8rem; color:var(--color-accent); padding-inline:.25rem; }
.paint { display:grid; grid-template-columns:1.07fr 1fr; gap:clamp(1.1rem,2.5vw,2.3rem); align-items:center; }
.stickers { aspect-ratio:1; width:100%; display:grid; grid-template:repeat(3,minmax(0,1fr)) / repeat(3,minmax(0,1fr)); gap:3%; background:var(--color-bg-deep); border-radius:14px; padding:3%; }
.sticker { display:grid; place-items:center; background:linear-gradient(145deg,#fff1,transparent), var(--tile); color:#111827b8; padding:0; border:0; border-radius:14%; cursor:crosshair; box-shadow:inset 0 2px #ffffff36,inset 0 -2px #0002; transition:transform .15s; }
.sticker:enabled:hover { transform:scale(.94); }
.sticker:enabled:active { transform:scale(.87); }
.sticker:disabled { cursor:default; }
.sticker span { font-weight:700; font-size:1.15rem; }
.sticker.empty { box-shadow:inset 0 0 0 1px var(--color-border); background:var(--color-surface-strong); }
.palette { display:grid; grid-template-columns:repeat(2,minmax(0,1fr)); gap:.75rem .55rem; }
.swatch { display:flex; align-items:center; gap:.38rem; min-height:3.25rem; padding:.45rem .58rem; background:var(--color-surface-soft); border:1px solid var(--color-border-soft); font-size:.9rem; color:var(--color-text); }
.swatch i { width:1.5rem; aspect-ratio:1; border-radius:50%; display:grid; place-items:center; background:var(--tile); color:var(--color-bg-deep); }
.swatch small { font-size:.8rem; font-variant-numeric:tabular-nums; color:var(--color-text-muted); margin-left:auto; }
.swatch.excess small { color:var(--color-danger); font-weight:700; }
.swatch[aria-pressed=true] { border-color:var(--tile); background:color-mix(in srgb, var(--tile) 9%, var(--color-surface)); }
p { margin:1.25rem 0; line-height:1.6; font-size:.82rem; color:var(--color-text-muted); }
.warning { color:var(--color-danger); }
.success { color:var(--color-ok); }
.actions { gap:.8rem; margin-top:auto; }
.actions button { min-height:3rem; }
.actions .button--primary { flex:1; }
@media (min-width:56.01rem) and (max-height:51rem) {
  .faces { margin-top:.5rem; }
  .orientation { min-height:3rem; }
  p { margin:.85rem 0; }
}
@media (max-width:56rem) {
  .editor { scroll-margin-top:4rem; }
  .actions { order:-2; margin:.35rem 0 .9rem; }
  p.warning, p.success { order:-1; margin:0 0 .6rem; }
  p { margin-bottom:0; }
}
@media (max-width:68rem) and (min-width:56.01rem), (max-width:32rem) {
  .swatch { gap:.25rem; padding:.4rem; }
  .swatch i { width:1.22rem; }
}
@media (max-width:29rem) {
  .faces { gap:.1rem; margin-top:.4rem; }
  .side { padding:.42rem 0; }
  .paint { display:flex; align-items:center; flex-direction:column; gap:.85rem; }
  .stickers { width:10.5rem; }
  .palette { grid-template-columns:repeat(6,minmax(0,1fr)); width:100%; gap:.24rem; }
  .swatch { display:grid; grid-template-columns:auto auto; justify-content:center; row-gap:.2rem; font-size:.78rem; padding:.35rem .1rem; }
  .swatch i { grid-column:span 2; justify-self:center; width:1.4rem; }
  .orientation { min-height:3.1rem; font-size:.8rem; }
  p { margin:.75rem 0 0; }
  .actions { gap:.55rem; }
  .actions .button { padding:.55rem .75rem; }
}
@media (prefers-reduced-motion:no-preference) {
  .spin { animation:spin .8s linear infinite; }
  @keyframes spin { to { transform:rotate(360deg); } }
}
</style>
