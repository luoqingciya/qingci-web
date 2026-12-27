<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { BookOpen, Box, Brush, Grid2x2, Keyboard, Move3d, RotateCcw, Scan, ScanLine, Shuffle, X } from '@lucide/vue'
import SiteHeader from '../../components/SiteHeader.vue'
import SiteFooter from '../../components/SiteFooter.vue'
import { useSiteStore } from '../../stores/site'
import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
import CubeStage from '../../features/cube/CubeStage.vue'
import CubeEditor from '../../features/cube/CubeEditor.vue'
import CubePlayback from '../../features/cube/CubePlayback.vue'
import CubeScanner from '../../features/cube/CubeScanner.vue'
import { FACES, SOLVED, scramble } from '../../features/cube/logic'
import { colors, faces, fromAlgorithm, stickerName } from '../../features/cube/model'
import { useCube } from '../../features/cube/useCube'
import { usePaintStroke } from '../../features/cube/usePaintStroke'

const site = useSiteStore()
const dialog = useDialog()
const cube = useCube()
const strokeEvents = usePaintStroke(cube)
const paint3d = ref(false)
const stage = ref<InstanceType<typeof CubeStage>>()
const bench = ref<HTMLDivElement>()
const guide = ref<HTMLDialogElement>()
const scanning = ref(false)
const flat = ref(false)
const playback = computed(() => cube.moves.length > 0)

function replaceInput(state: string) {
  cube.edit(state, true)
  stage.value?.resetView()
}

async function enterMoves() {
  const text = await dialog.promptOne({
    title: '输入打乱公式',
    label: '从六面同色开始执行',
    message: '用 U、D、L、R、F、B 表示上、下、左、右、前、后。加单引号表示逆时针，加 2 表示转半圈。',
    placeholder: "例如 R U R' U'",
    confirmText: '应用公式',
    validate: v => fromAlgorithm(v) ? null : '请使用大写面名和标准转动记号，例如 R U2 F′。',
  })
  if (text) {
    const state = fromAlgorithm(text)
    if (state) replaceInput(state)
  }
}

function keyboard(event: KeyboardEvent) {
  if (!playback.value || event.defaultPrevented || event.altKey || event.metaKey || event.ctrlKey ||
      document.querySelector('dialog[open], [aria-modal=true]') || event.target instanceof HTMLInputElement) return
  if (event.code === 'Space' && event.target === document.body && !event.repeat) {
    event.preventDefault()
    cube.togglePlay()
  } else if (['ArrowLeft', 'ArrowRight'].includes(event.key) && !cube.turning) {
    event.preventDefault()
    cube.pause()
    cube.advance(event.key === 'ArrowRight' ? 1 : -1)
  }
}

watch(playback, async active => {
  if (!active) return
  flat.value = false
  stage.value?.resetView()
  await nextTick()
  const panel = bench.value
  if (!panel) return
  const controls = panel.querySelector('.controls')
  if (panel.getBoundingClientRect().top < 0 || (controls && controls.getBoundingClientRect().bottom > window.innerHeight)) {
    panel.scrollIntoView({ block: 'start' })
  }
})

onMounted(() => {
  setPageMeta({ title: '三阶魔方复原', description: '拍照识别或手动填入六面颜色，在浏览器内比较复原方案，跟随立体动画逐步还原。' })
  window.addEventListener('keydown', keyboard)
})
onBeforeUnmount(() => window.removeEventListener('keydown', keyboard))
</script>

<template>
  <div class="cube-page public-site">
    <SiteHeader area="home" />
    <main>
      <header class="head">
        <h1>三阶魔方复原</h1>
        <button v-if="!playback" class="bare recognize" :disabled="cube.computing || !!cube.draft"
          @click="scanning = true"><ScanLine :size="17" />图像识别</button>
        <button class="bare help" aria-label="使用说明" @click="cube.pause(); guide?.showModal()"><BookOpen :size="17" /><span>使用说明</span></button>
      </header>
      <div ref="bench" class="bench" v-bind="strokeEvents">
        <section class="scene" aria-label="魔方预览">
          <div class="toolbar">
            <div role="group" aria-label="预览模式">
              <button class="bare" :aria-pressed="!flat" @click="flat = false"><Box :size="16" />立体</button>
              <button class="bare" :aria-pressed="flat" @click="flat = true"><Grid2x2 :size="16" />展开</button>
            </div>
            <div v-if="!flat">
              <button v-if="!playback" class="bare brush" :aria-pressed="paint3d" :disabled="cube.computing" @click="paint3d = !paint3d">
                <Brush :size="16" :style="paint3d ? { color: colors[cube.brush] } : undefined" />拖动填色
              </button>
              <button class="bare icon reset-camera" title="视角回正" aria-label="视角回正" @click="stage?.resetView()"><Scan :size="18" /></button>
            </div>
          </div>
          <div class="preview" :class="{ flat }">
            <svg v-show="!flat" class="orbit" viewBox="0 0 400 400" fill="none" aria-hidden="true">
              <circle cx="200" cy="200" r="187" stroke="currentColor" opacity=".18" />
              <circle cx="200" cy="200" r="178" stroke="currentColor" stroke-dasharray="1 10.18" stroke-width="3" opacity=".32" />
              <path d="M13 200h13m348 0h13M200 13v13m0 348v13" stroke="currentColor" opacity=".6" />
              <g fill="currentColor">
                <circle cx="39" cy="105" r="2.4" /><circle cx="348" cy="314" r="2.4" />
                <path d="m323 51 2 6 6 2-6 2-2 6-2-6-6-2 6-2Z" />
              </g>
            </svg>
            <CubeStage v-show="!flat" ref="stage" :state="cube.state" :move="cube.turning"
              :painting="paint3d && !playback && !cube.computing"
              :highlight="cube.moves[cube.step]" :duration="cube.duration" :colors="colors"
              @pick="cube.paint" @turned="cube.landed" />
            <div v-if="flat" class="net" :data-paint="!playback && !cube.computing ? '' : undefined" aria-label="魔方展开图">
              <div v-for="(f, i) in FACES" :key="f" :style="{ gridArea: f }" class="net-face"
                :class="{ selected: playback ? cube.moves[cube.step]?.[0] === f : cube.face === f }">
                <button v-for="n in 9" :key="n" :disabled="playback || cube.computing"
                  :data-index="i * 9 + n - 1"
                  :style="{background: colors[cube.state[i * 9 + n - 1]]}"
                  :aria-label="faces[f].side + '面第' + n + '格，' + stickerName(cube.state[i * 9 + n - 1])"
                  @click="!$event.detail && cube.paint(i * 9 + n - 1)">{{ n === 5 ? f : '' }}</button>
              </div>
            </div>
          </div>
          <p class="scene-hint">
            <template v-if="flat">{{ playback ? '每次转动结束后更新展开图' : '拖动可跨面连涂，点中心切换录入面' }}</template>
            <template v-else-if="paint3d && !playback"><Brush :size="15" :style="{color: colors[cube.brush]}" />拖动涂{{ faces[cube.brush].color }}色，拖动空白处旋转视角</template>
            <template v-else><Move3d :size="16" />拖动旋转视角{{ playback ? '，高亮层为下一步' : '，点按方格填色' }}</template>
          </p>
          <div v-if="!playback" class="prepare">
            <button class="bare" :disabled="cube.computing" @click="replaceInput(scramble())"><Shuffle :size="16" />随机打乱</button>
            <button class="bare" :disabled="cube.computing" @click="enterMoves"><Keyboard :size="17" />输入公式</button>
            <button class="bare" :disabled="cube.computing || cube.input === SOLVED" @click="replaceInput(SOLVED)"><RotateCcw :size="16" />重置</button>
          </div>
          <div v-else class="grip"><span>握持方向</span><i :style="{background:colors.U}" />白色在上<i :style="{background:colors.F}" />绿色在前</div>
        </section>
        <CubePlayback v-if="playback" :cube="cube" />
        <CubeEditor v-else :cube="cube" />
      </div>
    </main>
    <SiteFooter :config="site.config" landscape />
    <CubeScanner v-if="scanning" :cube="cube" @close="scanning = false" />
    <dialog ref="guide" class="guide" aria-labelledby="guide-title" @click.self="guide?.close()">
      <article>
        <header><h2 id="guide-title">使用说明</h2><button class="bare icon" aria-label="关闭说明" @click="guide?.close()"><X :size="18" /></button></header>
        <h3>对准中心块</h3>
        <p>以白色中心朝上、绿色中心朝前、红色中心朝右为准。中心块的位置固定，录入其余 48 格即可。</p>
        <h3>照着实物填色</h3>
        <p>选「录入实物」或「清空颜色」，再选要填的面。正对该面，四个侧面都让白色在上。录入顶面时让蓝色在上，底面则让绿色在上。</p>
        <p>选好颜色，在九宫格或展开图上按住拖动即可连涂。立体视图先打开「拖动填色」。每笔可一次撤销，单点同色格可擦除。色板上的数字是各色已填格数。</p>
        <h3>拍照识别</h3>
        <p>点「图像识别」，按提示正对一面拍摄或选择照片，让整面贴合九宫格。可以拖动、缩放、旋转照片。请核对带问号的格子，选色后点格子校正。每确认一面可撤销一次。</p>
        <h3>选择方案</h3>
        <p>最多显示三套经验证的方案，优先推荐步数较少的路线。每转一层算一步，半圈也算一步。切换方案将回到录入时的状态。</p>
        <h3>跟着步骤转动</h3>
        <p>回到白顶绿前，按「生成复原步骤」。U、D、L、R、F、B 分别指上、下、左、右、前、后面。正对要转的面看，R 是顺时针，R′ 是逆时针，R2 是半圈。左右键可前后步进，聚焦立体魔方时方向键用来旋转视角。</p>
        <p>颜色和进度仅保存在当前浏览器。若只是想试试，直接用示例或随机打乱即可。</p>
        <button class="button button--primary" @click="guide?.close()">知道了</button>
      </article>
    </dialog>
  </div>
</template>

<style scoped>
.cube-page { display:flex; flex-direction:column; }
main { width:min(100% - 3rem, 69rem); margin:auto; flex:1; padding:clamp(1.2rem,3.5vh,3rem) 0 3rem; }
.head,.toolbar,.toolbar div,.prepare,.grip,.guide header,.scene-hint { display:flex; align-items:center; }
.head,.toolbar,.guide header { justify-content:space-between; }
.head { margin-bottom:1.4rem; gap:.4rem; flex-wrap:nowrap; }
.head h1 { margin:0 auto 0 0; }
.head .recognize { color:var(--color-accent); background:var(--color-accent-soft); margin-right:.4rem; }
:where(.cube-page) :deep(:where(.bare)) {
  background-color:transparent; border:1px solid transparent; border-radius:var(--radius-sm);
  cursor:pointer; min-height:2.75rem; color:var(--color-text-muted);
  transition:background-color .18s,border-color .18s,color .18s;
}
.cube-page :deep(.bare:disabled) { opacity:.45; cursor:default; }
.cube-page :deep(.bare:enabled:hover:not([aria-pressed=true],[aria-current])) { color:var(--color-text); background-color:var(--color-hover); }
.cube-page :deep(.icon) { width:2.75rem; display:grid; place-items:center; padding:0; }
.cube-page :deep(h2) { margin:0; font-size:1.22rem; font-weight:600; }
.bare,.toolbar .bare { display:inline-flex; gap:.5rem; align-items:center; justify-content:center; font-size:.88rem; padding:.35rem .75rem; }
.bench {
  display:grid; grid-template-columns:minmax(0,1.07fr) minmax(0,1fr); overflow:hidden;
  background:var(--color-canvas); border:1px solid var(--color-border);
  box-shadow:var(--shadow-card); border-radius:var(--radius-xl); scroll-margin-top:5rem;
}
.bench > section { min-width:0; }
.bench > section:not(.scene) { padding:1.6rem clamp(1.5rem,3vw,2.55rem) 2rem; }
.scene {
  display:flex; flex-direction:column; justify-content:space-between;
  background:radial-gradient(ellipse at 52% 46%, #3c485d73, transparent 70%),
    linear-gradient(147deg,var(--color-sheen),transparent 37%),var(--color-input);
  border-right:1px solid var(--color-border-soft);
  padding:1.55rem 1.8rem 1rem;
}
.toolbar div { gap:.2rem; }
.toolbar .bare[aria-pressed=true] { color:var(--color-accent); background:var(--color-accent-soft); }
.toolbar .reset-camera { padding:0; }
.bench :deep([data-paint]) { touch-action:none; user-select:none; -webkit-user-select:none; -webkit-touch-callout:none; }
.preview { position:relative; display:grid; place-items:center; flex:1; width:100%; min-height:20.5rem; }
.orbit, .cube-stage { position:absolute; inset:0; margin:auto; }
.orbit { width:min(100%,24rem); height:100%; color:var(--color-accent); pointer-events:none; }
.cube-stage { max-height:24rem; max-width:26rem; }
.scene-hint { justify-content:center; gap:.42rem; margin:.25rem 0 1.2rem; color:var(--color-text-dim); font-size:.81rem; }
.prepare,.grip { border-top:1px solid var(--color-border-soft); padding-top:.7rem; justify-content:center; gap:clamp(.4rem,1.7vw,1.6rem); }
.grip { font-size:.88rem; color:var(--color-text-secondary); gap:.55rem; min-height:3.5rem; }
.grip i { width:.8rem; height:.8rem; border-radius:50%; margin-left:.4rem; }
.grip span { color:var(--color-text-dim); }
.net { display:grid; grid-template-areas:". U . ." "L F R B" ". D . ."; gap:2.5%; width:min(100%,29rem); aspect-ratio:4/3; }
.net-face { display:grid; grid-template-columns:repeat(3,1fr); grid-template-rows:repeat(3,1fr); gap:5%; border-radius:8%; }
.net-face.selected { outline:1px solid var(--color-accent); outline-offset:.24rem; }
.net-face button { border:0; cursor:crosshair; border-radius:17%; color:var(--color-bg-deep); font-size:.8rem; padding:0; font-weight:600; }
.net-face button:enabled:hover { transform:scale(.91); }
.net-face button:disabled { cursor:default; }
.guide { width:min(30rem,100% - 2rem); margin:auto; color:var(--color-text); padding:0; background:var(--color-surface); border:1px solid var(--color-border); border-radius:var(--radius-lg); }
.guide::backdrop { background:var(--color-overlay); }
.guide article { padding:1.25rem 1.55rem 1.6rem; }
.guide h3 { margin-top:1rem; font-size:.98rem; color:var(--color-accent); }
.guide p { color:var(--color-text-muted); font-size:.9rem; line-height:1.8; margin-top:.55rem; }
.guide .button { width:100%; min-height:2.8rem; margin-top:1.45rem; }
@media (min-width:56.01rem) and (max-height:51rem) {
  main { padding-top:.8rem; }
  .head { margin-bottom:1rem; }
  .bench > section:not(.scene) { padding-block:1rem 1.2rem; }
  .scene { padding-block:1rem .65rem; }
  .scene-hint { margin-bottom:.8rem; }
}
@media(max-width:56rem) {
  main { width:min(100% - 2rem,35rem); padding:1rem 0 2.5rem; }
  .bench { grid-template-columns:1fr; }
  .scene { border:0; border-bottom:1px solid var(--color-border-soft); padding:1rem 1.4rem .55rem; }
  .preview { min-height:clamp(14rem,30vh,19rem); }
  .preview.flat { min-height:0; padding:1rem 0; }
  .scene-hint { margin-bottom:.6rem; }
  .prepare { padding-top:.32rem; }
  .grip { padding-top:.3rem; }
  .bench > section:not(.scene) { padding:1rem 1.4rem 1.5rem; }
}
@media (max-width:32rem) {
  main { width:calc(100% - 1.3rem); padding-top:.65rem; }
  .head { margin:0 .25rem .85rem; gap:.2rem; }
  .cube-page .head h1 { font-size:clamp(1.18rem,5.9vw,1.45rem); }
  .head .help { width:2.75rem; padding-inline:.25rem; }
  .head .help span { display:none; }
  .head .recognize { margin-right:0; padding-inline:.55rem; font-size:.82rem; gap:.35rem; }
  .scene { padding:.5rem .6rem .25rem; }
  .toolbar .bare, .prepare .bare { padding-inline:.55rem; font-size:.8rem; gap:.34rem; }
  .prepare { gap:0; justify-content:space-around; }
  .scene-hint { font-size:.76rem; }
  .preview { min-height:clamp(12.5rem,27svh,16rem); }
  .net { width:95%; }
  .grip { font-size:.8rem; }
  .bench > section:not(.scene) { padding:.65rem .8rem 1rem; }
}
@media (max-width:23rem) {
  .head .recognize { padding-inline:.3rem; }
  .toolbar .bare { padding-inline:.3rem; gap:.2rem; }
}
</style>
