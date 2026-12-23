<script setup lang="ts">
import { useId } from 'vue'

const id = useId()
</script>

<template>
  <svg class="horizon" aria-hidden="true" focusable="false" viewBox="0 0 740 168" fill="none">
    <defs>
      <radialGradient :id="id + '-halo'">
        <stop stop-color="#f6ca80" stop-opacity=".35" />
        <stop offset=".5" stop-color="#e6b475" stop-opacity=".11" />
        <stop offset="1" stop-color="#e6b475" stop-opacity="0" />
      </radialGradient>
      <linearGradient :id="id + '-moon'" x2="0" y2="1">
        <stop stop-color="#fff8dd" /><stop offset="1" stop-color="#dfa868" />
      </linearGradient>
      <linearGradient :id="id + '-ridge'" x2="0" y2="1">
        <stop stop-color="#454252" /><stop offset="1" stop-color="#171b29" />
      </linearGradient>
      <path :id="id + '-star'" d="M0 -6Q0 0 5 0Q0 0 0 6Q0 0 -5 0Q0 0 0 -6" fill="#fae3b2" />
    </defs>
    <ellipse cx="477" cy="94" rx="271" ry="131" :fill="'url(#' + id + '-halo)'" />
    <g stroke="#ebcd95" stroke-width=".7">
      <circle cx="477" cy="75" r="59" opacity=".22" />
      <path d="M375 108A106 106 0 0 1 561 10M574 34Q591 63 581 97" opacity=".28" />
      <path d="M139 125Q335 4 619 45T721 35" opacity=".25" />
    </g>
    <g fill="#efd09a">
      <circle cx="569" cy="23" r="2.6"/><circle cx="346" cy="57" r="1.9"/>
      <circle v-for="n in 47" :key="n" :cx="95+(n*151)%628" :cy="9+(n*n*7)%94"
        :r=".5+n%4*.18" :opacity=".28+n%5*.12" />
    </g>
    <g class="stars">
      <use :href="'#' + id + '-star'" x="293" y="35" />
      <use :href="'#' + id + '-star'" x="406" y="58" />
      <use :href="'#' + id + '-star'" x="610" y="44" />
    </g>
    <circle class="moon" cx="477" cy="75" r="32" :fill="'url(#' + id + '-moon)'" />
    <g stroke-linejoin="round" stroke-width=".9">
      <path fill="#776453" stroke="#d7b685" opacity=".66"
        d="M209 116L275 97 308 102 339 87 368 93 410 75 430 82 442 81 463 92 484 87 501 90 538 69 568 77 594 64 660 102 713 121Z" />
      <path :fill="'url(#' + id + '-ridge)'" stroke="#c2a678"
        d="M100 122L193 91 220 97 264 78 284 81 315 69 337 81 352 81 382 97 411 88 438 96 473 108 516 91 537 88 584 60 605 68 621 65 679 95 740 77V129H100Z" />
      <path stroke="#ebca90" opacity=".53"
        d="M259 80L305 83 313 78 327 79M315 69L313 78 297 91 303 91 274 108M584 60L587 70 555 95 572 91 537 109M587 70L601 82 595 79 605 95M411 88L393 104" />
      <path fill="#111520" stroke="#a19177"
        d="M0 129L64 107 147 108 208 94 242 101 267 99 321 114 353 105 396 114 423 120 484 121 524 114 553 103 582 107 622 83 631 84 685 57 740 71V157H0Z" />
      <path stroke="#e3bc79" opacity=".6" d="M685 57L649 91 666 88 629 111M685 57L690 65 712 86 687 76 682 78 675 74M578 113L622 91 607 105M209 94L238 114 218 106 200 109" />
    </g>
    <path fill="#2b2a32" d="M135 120H683V168H135Z" />
    <path stroke="#d4b482" opacity=".44" d="M167 120H677M246 124H414M544 125H656M302 132H414M394 144H447M528 133H607M366 151H401M525 153H548" />
    <g class="glint" stroke="#ffe2a5" stroke-linecap="round">
      <path d="M443 121H514M457 124H493M474 127H505M452 130H481M468 134H486M477 139H500M448 143H482M470 150H493M479 155H485" />
    </g>
    <path fill="#10121b" stroke="#8e7d64" d="M0 93L98 98 120 89 202 115 249 114 289 128 390 138 275 143 441 168H0M740 88L654 108 616 128 547 137 637 143 502 168H740" />
    <path fill="#13151e" stroke="#bda783" stroke-width=".7" d="M398 55Q409 54 414 60Q418 53 427 52Q420 54 414 63Q409 57 398 55M377 70Q384 69 389 73Q392 68 400 67Q394 69 389 76Q384 71 377 70" />
  </svg>
</template>

<style scoped>
.horizon { pointer-events:none; display:block; mask-image:linear-gradient(90deg,transparent,#000 34%); }
@media (prefers-reduced-motion:no-preference) {
  .moon { animation:moonrise 860ms var(--ease-out) backwards; }
  .stars { animation:starlight 1.6s ease-out both; }
  .glint { animation:reflection 1.2s ease-out backwards; }
}
@keyframes moonrise { from { transform:translateY(25px); opacity:.15; } }
@keyframes starlight { from { opacity:0; } 40% { opacity:1; } to { opacity:.65; } }
@keyframes reflection { from { opacity:0; } 55% { opacity:.35; } }
</style>
