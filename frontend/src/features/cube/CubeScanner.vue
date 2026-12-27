<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { ArrowUp, Camera, CameraOff, Check, ImagePlus, RotateCw, ScanLine, X, ZoomIn } from '@lucide/vue'
import { FACES, validateCube, type Face } from './logic'
import { blank, colors, faceOrder, faces, palette, stickerName } from './model'
import type { CubeSession } from './useCube'
import { frameSize, margin, useCubeCapture } from './useCubeCapture'

const { cube } = defineProps<{ cube: CubeSession }>()
const emit = defineEmits<{ close: [] }>()
const dialog = ref<HTMLDialogElement>()
const file = ref<HTMLInputElement>()
const {
  zoom, busy, live, reviewing, readings, corrections, error, flush,
  openCamera, stopCamera, capture, loadPhoto, resetFrame, rotate, beginPan, pan, endPan,
} = useCubeCapture()
const brush = ref<Face>(cube.brush)
const fresh = ref(cube.remaining === 0)
const started = ref(false)
const base = computed(() => fresh.value ? blank : cube.input)
const face = ref(filled(cube.face) ? faceOrder.find(f => !filled(f)) ?? cube.face : cube.face)
const side = computed(() => faces[face.value])
const center = computed(() => readings.value[4]?.color)
const mismatch = computed(() => reviewing.value && center.value !== face.value)
const missing = computed(() => readings.value.some(cell => cell.color === '?'))
const uncertain = computed(() => readings.value.some(cell => cell.uncertain))
const edited = computed(() => corrections.value.some(Boolean))
const showFresh = computed(() => !started.value && cube.input !== blank)
const count = computed(() => faceOrder.filter(f => filled(f)).length)
watch(face, () => { corrections.value[4] = undefined })

function filled(f: Face) {
  const offset = FACES.indexOf(f) * 9
  return !base.value.slice(offset, offset + 9).includes('?')
}

function correct(index: number) {
  corrections.value[index] = index === 4 ? face.value : brush.value
}

function accept() {
  flush()
  if (!reviewing.value || missing.value || mismatch.value || busy.value) return
  const offset = FACES.indexOf(face.value) * 9
  const result = readings.value.map(r => r.color).join('')
  cube.edit(base.value.slice(0, offset) + result + base.value.slice(offset + 9))
  cube.face = face.value
  fresh.value = false
  started.value = true
  resetFrame()
  const index = faceOrder.indexOf(face.value)
  const next = [...faceOrder.slice(index + 1), ...faceOrder.slice(0, index)].find(f => !filled(f))
  if (next) {
    face.value = next
    dialog.value?.scrollTo(0, 0)
  } else {
    cube.error = validateCube(cube.input) ?? ''
    dialog.value?.close()
  }
}

onMounted(() => dialog.value?.showModal())
</script>

<template>
  <dialog ref="dialog" class="scanner" aria-labelledby="scanner-title" @close="emit('close')">
    <article>
      <header>
        <ScanLine :size="21" /><h2 id="scanner-title">图像识别</h2>
        <span>已填 {{ count }} / 6 面</span>
        <button class="bare icon" aria-label="关闭识别" @click="dialog?.close()"><X :size="19" /></button>
      </header>
      <div class="sides" role="group" aria-label="选择拍摄面">
        <button v-for="f in faceOrder" :key="f" class="bare" :aria-pressed="f === face" @click="face = f">
          <i :style="{ background: colors[f] }"><Check v-if="filled(f)" :size="12" :stroke-width="3" /></i>
          {{ faces[f].side }}面
        </button>
      </div>
      <div class="orientation">
        正对<b :style="{ color: colors[face] }">{{ side.color }}色</b>中心
        <ArrowUp :size="15" :style="{ color: colors[side.top] }" />
        <b :style="{ color: colors[side.top] }">{{ faces[side.top].color }}色</b>中心朝上
      </div>
      <div class="layout">
        <div class="source" :class="{ reviewing }">
          <div class="frame">
            <video ref="video" v-show="live || busy === 'camera'" autoplay muted playsinline />
            <canvas v-show="reviewing" ref="canvas" :width="frameSize" :height="frameSize"
              aria-label="拖动调整照片位置" @pointerdown="beginPan" @pointermove="pan" @lostpointercapture="endPan" />
            <div v-if="!reviewing && !live" class="placeholder">
              <ScanLine :size="42" :stroke-width="1.3" />
              <strong>{{ busy ? '正在打开…' : '将魔方一面对齐取景框' }}</strong>
              <span>保持正对，避开反光</span>
            </div>
            <div v-else class="guides" aria-hidden="true" :style="{ inset: (margin/frameSize*100)+'%' }">
              <i v-for="n in 9" :key="n" />
            </div>
          </div>
          <div v-if="reviewing" class="adjust">
            <ZoomIn :size="16" />
            <input v-model.number="zoom" type="range" min="0.75" max="5" step="0.01" aria-label="缩放照片" />
            <button class="bare icon" title="顺时针旋转照片" aria-label="顺时针旋转照片" @click="rotate"><RotateCw :size="17" /></button>
          </div>
          <div class="tools">
            <input ref="file" type="file" accept="image/*" hidden @change="loadPhoto" />
            <button class="button" aria-label="选择照片" @click="file?.click()"><ImagePlus :size="16" /><span>选择照片</span></button>
            <button v-if="live && !reviewing" class="button button--primary" @click="capture"><Camera :size="16" />拍照识别</button>
            <button v-else-if="live" class="button" aria-label="重拍" @click="resetFrame"><Camera :size="16" /><span>重拍</span></button>
            <button v-else-if="!busy" class="button" aria-label="打开相机" @click="openCamera"><Camera :size="16" /><span>打开相机</span></button>
            <button v-if="live || busy === 'camera'" class="bare icon" :class="{ active: live }" title="关闭相机" aria-label="关闭相机" @click="stopCamera"><CameraOff :size="17" /></button>
          </div>
          <p v-if="error" role="alert">{{ error }}</p>
        </div>
        <div v-if="!reviewing" class="intro">
          <h3>{{ live ? '对齐后拍照' : '逐面录入实物' }}</h3>
          <p>让整面贴合九宫格。换面时转动整个魔方，别拧动单层。</p>
          <p>照片只在本机识别，不会上传。关闭窗口即停止取景。</p>
          <label v-if="showFresh">
            <input v-model="fresh" type="checkbox" />首次填入时清空其他面
          </label>
        </div>
        <div v-else class="review">
          <div class="review-head">
            <label v-if="showFresh"><input v-model="fresh" type="checkbox" />填入时清空其他面</label>
            <h3 v-else>核对颜色</h3>
            <button v-if="edited" class="bare revert" @click="corrections = []">撤销校色</button>
            <span v-else>可拖动照片</span>
          </div>
          <div class="paint">
            <div class="cells" role="group" aria-label="识别结果">
              <button v-for="(reading, i) in readings" :key="i" :class="{ corrected: corrections[i] }"
                :style="{ background: colors[reading.color] }"
                :aria-label="'识别第' + (i+1) + '格，' + stickerName(reading.color) + (i === 4 ? '，校正为' + side.color + '色中心' : '')"
                @click="correct(i)">
                <span v-if="reading.uncertain || (i === 4 && mismatch)">?</span>
                <template v-else-if="i === 4">{{ face }}</template>
              </button>
            </div>
            <div class="brushes" role="group" aria-label="校正颜色">
              <button v-for="f in palette" :key="f" class="bare" :aria-label="'选' + faces[f].color + '色'"
                :aria-pressed="brush === f" @click="brush = f">
                <i :style="{ background: colors[f] }"><Check v-if="brush === f" :size="15" :stroke-width="3" /></i>
              </button>
            </div>
          </div>
          <p role="status" :class="{ alert: mismatch || uncertain }">
            <template v-if="mismatch">
              {{ center === '?' ? '中心不清晰' : '中心像' + stickerName(center) }}，请切换拍摄面，或点中间格校正为{{ side.color }}色。
            </template>
            <template v-else-if="missing">请选色后补齐灰色格子，或调整取景。</template>
            <template v-else-if="uncertain">请核对带问号的格子。选色后点格子可校正。</template>
            <template v-else>请比对实物，选色后点格子可校正。</template>
          </p>
          <button class="button button--primary" :disabled="mismatch || missing || !!busy" @click="accept">
            <Check :size="17" />{{ uncertain && !missing && !mismatch ? '已核对问号，' : '确认' }}{{ filled(face) ? '替换' : '填入' }}{{ side.side }}面
          </button>
        </div>
      </div>
    </article>
  </dialog>
</template>

<style scoped>
.scanner {
  width:min(44rem,100% - 1.5rem); max-width:none; max-height:94dvh; margin:auto; color:var(--color-text);
  background:var(--color-surface); border:1px solid var(--color-border); border-radius:var(--radius-lg);
  padding:0; overscroll-behavior:contain; box-shadow:var(--shadow-card);
}
.scanner::backdrop { background:var(--color-overlay); }
article { padding:1rem 1.6rem 1.6rem; }
header,.orientation,.tools,.adjust,.review-head,label,.bare,i,.placeholder { display:flex; align-items:center; }
header { gap:.6rem; color:var(--color-accent); }
header h2 { color:var(--color-text); }
header span,.review-head span { margin-left:auto; font-weight:400; font-size:.8rem; color:var(--color-text-muted); }
.sides { display:grid; grid-template-columns:repeat(6,1fr); margin-top:.65rem; gap:.35rem; }
.bare { justify-content:center; gap:.5rem; font-size:.88rem; padding:0; }
.bare[aria-pressed=true] { border-color:var(--color-accent-border); background:var(--color-accent-soft); color:var(--color-accent); }
i { justify-content:center; width:1rem; height:1rem; border-radius:50%; color:#12141b; }
.orientation { justify-content:center; font-size:.91rem; padding:.95rem 0 1.15rem; }
.orientation b { margin-inline:.2rem; }
.orientation svg { margin-left:1rem; }
.layout { display:grid; grid-template-columns:minmax(0,1.15fr) minmax(0,1fr); gap:1.65rem; align-items:center; }
.frame { position:relative; aspect-ratio:1; overflow:hidden; border-radius:var(--radius-md); background:radial-gradient(circle,#222835,#0b0e14); }
canvas,video,.placeholder { width:100%; height:100%; position:absolute; inset:0; object-fit:cover; }
canvas { touch-action:none; cursor:grab; background:var(--color-input); }
canvas:active { cursor:grabbing; }
.placeholder { flex-direction:column; justify-content:center; gap:.4rem; color:var(--color-text-muted); font-size:.84rem; }
.placeholder svg { color:var(--color-accent); margin-bottom:.6rem; }
.placeholder strong { font-size:.97rem; font-weight:500; color:var(--color-text); }
.guides {
  position:absolute; display:grid; grid-template-columns:repeat(3,1fr); pointer-events:none;
  outline:2px solid var(--color-accent); border-radius:4%; overflow:hidden; box-shadow:0 0 0 500px #0006;
}
.guides i { width:auto; height:100%; border-radius:0; border:1px solid #fff9; box-shadow:inset 0 0 2px #0009; }
.tools,.adjust { gap:.55rem; }
.tools { margin-top:.75rem; }
.tools .button { flex:1; min-height:2.8rem; font-size:.86rem; padding-inline:.35rem; }
.active { color:var(--color-accent); background:var(--color-accent-soft); }
.adjust { color:var(--color-text-muted); margin-top:.3rem; }
.adjust + .tools { margin-top:.1rem; }
.adjust input { min-width:0; width:0; flex:1; accent-color:var(--color-accent); height:2rem; cursor:pointer; }
h3 { font-size:1.02rem; font-weight:600; margin:0; }
p,label { color:var(--color-text-muted); font-size:.87rem; line-height:1.75; margin:.8rem 0 0; }
label { gap:.5rem; color:var(--color-text-secondary); cursor:pointer; }
label input { accent-color:var(--color-accent); }
.review-head { min-height:2.75rem; }
.review-head label { margin:0; }
.review-head .revert { margin-left:auto; color:var(--color-accent); font-size:.81rem; }
.review p { min-height:3.2em; font-size:.83rem; }
.review .button { width:100%; min-height:2.8rem; margin-top:.65rem; }
.alert { color:var(--color-accent); }
[role=alert] { color:var(--color-danger); }
.paint { margin:.45rem 0 .5rem; }
.cells { width:min(100%,12.3rem); aspect-ratio:1; margin:auto; display:grid; grid-template:repeat(3,1fr) / repeat(3,1fr); gap:3%; }
.cells button { display:grid; place-items:center; border:0; border-radius:14%; cursor:pointer; color:#111827b8; font-weight:700; padding:0; }
.cells button:hover { transform:scale(.94); }
.cells .corrected { box-shadow:inset 0 0 0 3px #10121b,0 0 0 1px var(--color-accent); }
.cells span { padding:.05rem .32rem; border-radius:50%; font-size:.8rem; background:#141722; color:white; }
.brushes { display:grid; grid-template-columns:repeat(6,1fr); gap:.1rem; margin-top:.9rem; }
.brushes i { width:1.55rem; height:1.55rem; }
@media(max-width:40rem) {
  .scanner { width:min(25rem,100% - 1rem); max-height:97dvh; }
  article { padding:.45rem .9rem 1rem; }
  .sides { gap:.12rem; margin-top:.2rem; }
  .sides .bare { font-size:.77rem; gap:.22rem; }
  .sides i { width:.76rem; height:.76rem; }
  .orientation { font-size:.83rem; padding:.45rem 0 .7rem; }
  .layout { grid-template-columns:minmax(0,1fr); gap:.85rem; }
  .frame { width:min(100%,36svh); margin:auto; }
  .reviewing { display:grid; grid-template-columns:minmax(0,1fr) auto; gap:.5rem; }
  .reviewing .frame { grid-column:1/-1; width:min(100%,clamp(11rem,96svh - 32rem,32svh)); }
  .reviewing p { grid-column:1/-1; }
  .reviewing .adjust,.reviewing .tools { margin:0; }
  .reviewing .tools .button { min-width:2.7rem; }
  .reviewing .tools span { display:none; }
  .intro h3 { display:none; }
  .intro p,label { margin-top:.25rem; font-size:.8rem; }
  .paint { display:flex; justify-content:center; gap:1.25rem; margin:.3rem 0 .45rem; }
  .review-head { margin-top:-.75rem; }
  .cells { width:8.5rem; margin:0; }
  .brushes { grid-template-columns:repeat(2,3.15rem); margin:0; }
  h3 { font-size:.92rem; }
  .review p { min-height:0; margin-top:.35rem; }
  .tools { margin-top:.55rem; gap:.3rem; }
  .tools .button { font-size:.8rem; }
}
@media(max-width:40rem) and (max-height:45rem) {
  .layout { gap:.7rem; }
  .reviewing .frame { width:clamp(9rem,96svh - 29rem,13rem); }
  .cells { width:7.5rem; }
  .brushes .bare { min-height:2.4rem; }
  .review p { display:none; }
  .review .alert { display:block; }
  .review .button { margin-top:.25rem; }
  .orientation { padding:.15rem 0 .4rem; }
}
@media(max-width:22rem) {
  article { padding-inline:.55rem; }
  .sides .bare { flex-direction:column; }
  .orientation svg { margin-left:.3rem; }
  .paint { gap:.65rem; }
  .adjust > svg { display:none; }
  .reviewing .adjust,.reviewing .tools,.reviewing { gap:.2rem; }
}
</style>
