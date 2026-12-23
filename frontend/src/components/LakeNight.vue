<script setup lang="ts">
/** 默认首页的夜景。固定种子使每次访问和窗口缩放后的山脊、灯光位置保持一致。 */
import { useId } from 'vue'

defineProps<{ distant?: boolean }>()
const id = useId()
function paint(name: string) { return 'url(#' + id + name + ')' }

let seed = 743
function random() {
  seed = (seed * 16807) % 2147483647
  return seed / 2147483647
}

// 逐层细分相邻控制点，远山轮廓平缓，近处有更细碎的岩脊。
function ridge(heights: number[], roughness: number) {
  let points = heights
  for (let i = 0; i < 6; i++) {
    points = points.flatMap((y, j) => j === 0 ? [y] :
      [(y + points[j - 1]) / 2 + (random() - .5) * roughness, y])
    roughness *= .55
  }
  return 'M' + points.map((y, j) => Math.round(1600 * j / (points.length - 1)) + ' ' + Math.round(y)).join('L') + 'V342H0Z'
}
const peaks = [
  ridge([85,120,112,147,104,174,212,189,236,219,180,199,130,155,92,133,110], 44),
  ridge([129,116,176,199,165,221,248,227,259,238,210,227,196,188,158,90,80], 36),
  ridge([172,192,160,214,230,258,279,261,282,269,252,224,240,193,206,166,119], 29),
  ridge([109,160,195,245,271,285,307,289,304,290,279,266,222,244,197,137,144], 22),
  ridge([205,244,262,273,291,311,319,321,323,317,307,294,288,274,264,238,212], 18),
]
const stars = Array.from({ length: 116 }, () => ({
  left: random() * 100 + '%', top: random() * 76 + '%', opacity: .22 + random() * .68,
}))
// 水面远处的波纹短而密，靠近下沿时逐渐变宽。
const ripples = Array.from({ length: 105 }, () => {
  const t = random() ** 2
  return { x: random() * 1600, y: 342 + t * 150, width: 6 + random() * (24 + t * 95), alpha: .04 + random() * .21 }
})
const lights = Array.from({ length: 32 }, () => ({ x: 1045 + random() * 197, y: 334 - random() * 6, r: random() + .5 }))
const pines = Array.from({ length: 86 }, (_, i) => {
  const distance = random()
  const size = (32 + random() * 150) * (1 - distance) + 8
  const x = i % 2 ? 1600 - distance * 450 : distance * 505
  return 'translate(' + x + ' ' + (426 + distance * 66) + ') scale(' + size / 120 + ')'
})
</script>

<template>
  <div class="night" :class="{ distant }" aria-hidden="true">
    <template v-if="!distant">
      <div v-once class="stars">
        <i v-for="(style, i) in stars" :key="i" :style="style" />
      </div>
      <div class="moon">
        <svg viewBox="-100 -100 200 200" fill="none">
          <defs>
            <linearGradient :id="id+'moon'" x2=".25" y2="1">
              <stop stop-color="#fff9df"/><stop offset="1" stop-color="#ebc387"/>
            </linearGradient>
          </defs>
          <g stroke="#f5d99c" stroke-width=".65">
            <circle r="62" opacity=".4" /><circle r="86" opacity=".21" stroke-dasharray="1 4" />
            <ellipse rx="130" ry="26" transform="rotate(-23)" opacity=".48" />
          </g>
          <circle r="42" :fill="paint('moon')" />
          <path d="M-42 7Q-3 25 41 -12A42 42 0 0 1 -42 7Z" fill="#cea882" opacity=".3" />
          <path d="M-65 0Q-72 42 64 -14" stroke="#fff2c6" stroke-width=".95" />
          <circle cx="-54" cy="-31" r="2.5" fill="#fae5ab" />
          <path d="M74 -59Q74 -50 82 -50Q74 -50 74 -41Q74 -50 66 -50Q74 -50 74 -59" fill="#fff1b7" />
        </svg>
      </div>
      <div class="meteor" />
    </template>
    <svg v-once class="land" viewBox="0 0 1600 520" preserveAspectRatio="none" fill="none">
      <defs>
        <linearGradient :id="id+'water'" x2="0" y2="1">
          <stop stop-color="#545367" /><stop offset=".2" stop-color="#30394f" />
          <stop offset=".68" stop-color="#151d2e" /><stop offset="1" stop-color="#090d16" />
        </linearGradient>
        <linearGradient :id="id+'mist'" x2="0" y2="1">
          <stop stop-color="#e6c191" stop-opacity="0"/><stop offset="1" stop-color="#e6c191" stop-opacity=".23"/>
        </linearGradient>
        <radialGradient :id="id+'cloud'">
          <stop stop-color="#f6d7c6" stop-opacity=".18" /><stop offset="1" stop-color="#d7c4c0" stop-opacity="0" />
        </radialGradient>
        <linearGradient :id="id+'fade'" x2="0" y2="1">
          <stop stop-color="#090d16" stop-opacity="0" /><stop offset="1" stop-color="#090d16" />
        </linearGradient>
        <path :id="id+'pine'" d="M0 -120L-5 -96 -2 -98 -12 -78 -6 -80 -16 -65 -8 -67 -21 -47 -12 -49 -24 -34 -16 -35 -28 -17 -2 -22 -2 0 2 0 2 -22 24 -19 14 -33 23 -31 11 -48 18 -46 8 -68 16 -62 6 -81 12 -77 2 -98 6 -95Z"/>
        <g :id="id+'hills'">
          <path v-for="(peak,i) in peaks" :key="i" :d="peak" :fill="['#686075','#454962','#303953','#1e2942','#101b31'][i]"
            stroke="#f8d798" :stroke-opacity=".38-i*.065" stroke-width=".85" />
          <path fill="#10192b" d="M0 243L215 276 358 311 521 319 670 337H0ZM1600 220L1379 297 1260 314 1174 324 1017 339H1600Z" />
          <g fill="#ffe2a9">
            <circle v-for="(p,i) in lights" :key="i" :cx="p.x" :cy="p.y" :r="p.r" />
          </g>
        </g>
      </defs>
      <use :href="'#'+id+'hills'" />
      <path :fill="paint('mist')" d="M0 238H1600V341H0Z"/>
      <g :fill="paint('cloud')" class="mist">
        <ellipse cx="384" cy="254" rx="375" ry="28" />
        <ellipse cx="600" cy="278" rx="325" ry="17" />
        <ellipse cx="1185" cy="248" rx="480" ry="36" />
        <ellipse cx="1030" cy="301" rx="340" ry="18" />
      </g>
      <path :fill="paint('water')" d="M0 341H1600V520H0Z"/>
      <use :href="'#'+id+'hills'" transform="translate(0 562) scale(1 -.65)" opacity=".48" />
      <path d="M296 341H1370" stroke="#ffdeaa" opacity=".32"/>
      <g fill="#ffd594" opacity=".4" class="gleam">
        <rect v-for="(p,i) in lights" :key="i" :x="p.x" :y="347 + (i%8)*3" :width="p.r*6" height="1" />
      </g>
      <g fill="#ebce99" class="ripples">
        <rect v-for="(p,i) in ripples" :key="i" :x="p.x" :y="p.y" :width="p.width" :opacity="p.alpha" height=".95" rx=".48" />
      </g>
      <g fill="#090e1c">
        <path d="M0 307L164 353 249 356 431 381 216 381 116 396 0 397ZM1600 292L1476 335 1390 344 1318 368 1188 380 1420 378 1600 417Z"/>
        <path d="M0 368L171 408 357 449 627 493 849 519 1040 498 1274 455 1600 369V520H0Z" />
        <use v-for="(tree,i) in pines" :key="i" :href="'#'+id+'pine'" :transform="tree" />
      </g>
      <path :fill="paint('fade')" d="M0 410H1600V522H0Z" />
    </svg>
    <svg v-if="!distant" class="boat" viewBox="0 0 130 95" fill="#080f1d">
      <defs>
        <radialGradient :id="id+'lamp'">
          <stop stop-color="#ffce6f" stop-opacity=".59" /><stop offset="1" stop-color="#ffa745" stop-opacity="0" />
        </radialGradient>
      </defs>
      <path d="M12 53Q68 64 115 52L103 63H28Z M44 59Q44 38 54 38H77Q84 40 88 58Z" />
      <path d="M50 54Q51 41 55 41Q61 41 62 54ZM65 43H75L77 54H68Z" fill="#ffcc78"/>
      <circle cx="63" cy="50" r="28" :fill="paint('lamp')" />
      <path d="M24 65H109M32 69H97" stroke="#111a2b" stroke-width="2"/>
      <path d="M53 66H77M48 70H65M57 74H72M62 79H69M55 84H62" stroke="#f9cb83" stroke-width="1.5" />
    </svg>
  </div>
</template>

<style scoped>
.night {
  position:absolute; inset:0; overflow:hidden; pointer-events:none;
  background:radial-gradient(ellipse 60% 29% at 56% 78%, #ba9067a8, transparent),
    linear-gradient(#080b15 0%,#10182b 43%,#252e43 66%,#534a60 80%,#090d16 87%);
  mask-image:linear-gradient(black 93%,transparent);
}
.stars { position:absolute; inset:0; mask-image:linear-gradient(transparent,black 18%); }
.stars i { position:absolute; border-radius:50%; width:2px; height:2px; background:#fee8b2; }
.stars i:nth-child(3n) { width:1px; height:1px; }
.stars i:nth-child(11n) { box-shadow:0 0 7px 1px #ffd79c; }
.stars i:nth-child(17n) { width:10px; height:12px; clip-path:polygon(50% 0,60% 40%,100% 50%,60% 60%,50% 100%,40% 60%,0 50%,40% 40%); }
.land { position:absolute; width:100%; bottom:0; height:59%; }
.moon {
  position:absolute; left:76%; top:27%; width:clamp(9rem,15vw,17rem); aspect-ratio:1;
  translate:-50% -50%; background:radial-gradient(circle,#ffdb903d,transparent 68%);
}
.moon svg { width:100%; overflow:visible; }
.boat { position:absolute; width:clamp(3rem,6vw,7rem); left:65%; top:85%; translate:-50% -63%; }
.meteor { position:absolute; width:11rem; height:1px; top:24%; left:17%; rotate:-29deg;
  background:linear-gradient(90deg,#ffe9bf,transparent); opacity:0; }
@media (max-width:48rem) {
  .land { height:44%; width:115%; left:-7%; }
  .moon { width:7.8rem; left:74%; top:23%; }
  .boat { top:89%; left:72%; }
}
@media (max-height:32rem) {
  .moon { top:34%; left:83%; width:6rem; }
  .land { height:44%; }
  .boat { top:89%; }
}
@media (prefers-reduced-motion:no-preference) {
  .moon { animation:ascend 1.5s var(--ease-out) backwards; }
  .meteor { animation:shoot 1.4s .45s ease-in both; }
  .stars i:nth-child(11n) { animation:glow 2.3s ease-in-out 2; }
  .ripples { animation:glow 2s ease-in-out 2; }
  .boat { animation:drift 4s ease-out; }
}
@keyframes ascend { from { transform:translateY(20px); opacity:.1; } }
@keyframes glow { 50% { opacity:.33; } }
@keyframes drift { from { transform:translateX(18px); } }
@keyframes shoot { 0% { transform:translateX(90%); } 32% { opacity:1; } 100% { transform:translateX(-130%); opacity:0; } }

.night.distant {
  position:absolute; inset:auto 0 0; height:clamp(14rem,32vh,22rem);
  opacity:.42; background:linear-gradient(transparent, #36426570 57%, transparent);
  mask-image:linear-gradient(transparent,black 35%,black 75%,transparent);
}
.distant .land { height:100%; }
.distant .ripples { animation:none; }
@media(max-width:48rem) {
  .distant .land { height:82%; }
  .hero--portal .moon { width:5.25rem; left:86%; top:29%; }
}

@media (prefers-reduced-motion:no-preference) {
  .night:not(.distant) .mist { animation:lake-mist 4.6s ease-out; }
  .night:not(.distant) .gleam { animation:shimmer 2.3s ease-in-out 2; }
}
@media (prefers-reduced-motion:no-preference) and (pointer:fine) {
  .moon svg,.stars,.boat { transition:translate .5s var(--ease-out); }
  .moon svg { translate:var(--look-x,0px) var(--look-y,0px); }
  .stars { translate:calc(var(--look-x,0px) * .4) calc(var(--look-y,0px) * .4); }
  .boat { translate:calc(-50% - var(--look-x,0px) * .55) -63%; }
}
@keyframes lake-mist { from { opacity:0; transform:translateX(-85px); } }
@keyframes shimmer { 50% { opacity:.12; transform:translateY(1px); } }
</style>
