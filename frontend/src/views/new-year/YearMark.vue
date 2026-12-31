<template>
  <svg class="year" viewBox="-45 -25 520 178" aria-hidden="true" fill="none">
    <defs>
      <linearGradient id="ny-metal" x1=".15" x2=".23" y2="1">
        <stop stop-color="#ffecaf" />
        <stop offset=".12" stop-color="#fffce6" />
        <stop offset=".38" stop-color="#ffd88a" />
        <stop offset=".52" stop-color="#ffa755" />
        <stop offset=".56" stop-color="#ffe79e" />
        <stop offset=".7" stop-color="#fff5ca" />
        <stop offset="1" stop-color="#e98a46" />
      </linearGradient>
      <linearGradient id="ny-gild" x2="1" y2=".3">
        <stop stop-color="#ff9230" />
        <stop offset=".17" stop-color="#fff5c4" />
        <stop offset=".47" stop-color="#99411a" />
        <stop offset=".63" stop-color="#ffe694" />
        <stop offset=".81" stop-color="#bb5b21" />
        <stop offset="1" stop-color="#fff1af" />
      </linearGradient>
      <linearGradient id="ny-glint">
        <stop stop-color="#fff9dc" stop-opacity="0" />
        <stop offset=".56" stop-color="#ffffef" />
        <stop offset="1" stop-color="#fff9dc" stop-opacity="0" />
      </linearGradient>
      <path id="ny-two" d="M6 38C6 19 24 3 53 3C80 3 95 17 95 37C95 65 61 75 19 105H71Q91 105 98 88L101 89L93 123H4V118C50 78 72 66 72 35C72 17 64 7 48 7C30 7 18 18 16 28C37 25 37 51 19 51C11 51 6 45 6 38Z"/>
      <g id="ny-year">
        <use href="#ny-two"/>
        <path fill-rule="evenodd" clip-rule="evenodd" d="M159 2C225 2 225 126 159 126C93 126 93 2 159 2ZM159 6C123 6 123 122 159 122C195 122 195 6 159 6Z"/>
        <use href="#ny-two" x="215"/>
        <path d="M334 5H428L429 9C400 53 382 83 382 112C382 130 355 130 358 111C361 85 392 54 416 23H353Q335 23 329 42L326 41Z"/>
      </g>
      <clipPath id="ny-clip"><use href="#ny-year" /></clipPath>
      <path id="ny-star" d="M0 -16Q1 -1 11 0Q1 1 0 16Q-1 1 -11 0Q-1 -1 0 -16Z"/>
      <path id="ny-orbit" d="M34 86C-83 132 -6 145 180 105S529 -1 418 12" />
    </defs>
    <g stroke="url(#ny-gild)">
      <use href="#ny-year" fill="#a84b24" stroke-width="1.8" y="3"/>
      <use href="#ny-year" fill="url(#ny-metal)" stroke-width="1.3"/>
    </g>
    <use href="#ny-year" stroke="#fffada" stroke-width=".9" transform="translate(0 -1)"/>
    <g clip-path="url(#ny-clip)">
      <path class="shine" fill="url(#ny-glint)" d="M-165 -20H-50L-120 145H-235Z"/>
    </g>
    <path d="M-8 129Q94 134 305 66Q448 22 445 13" opacity=".65" stroke="#ffc579" stroke-width=".65"/>
    <g stroke="#fff2b1">
      <use href="#ny-orbit" class="halo" stroke-width="1.1"/>
      <use href="#ny-orbit" opacity=".6" stroke-width="2.8" stroke-dasharray=".5 4" y="4" />
      <use href="#ny-orbit" class="streak" stroke-dasharray="40 630" stroke-width="2"/>
    </g>
    <g fill="#fff9d7" class="halo">
      <use href="#ny-star" x="159" y="65"/>
      <use href="#ny-star" class="glint" x="63" y="6"/>
      <use href="#ny-star" class="glint" x="402" y="40"/>
      <use href="#ny-star" transform="translate(311 102) scale(.55)"/>
      <use href="#ny-star" transform="translate(41 126) scale(.48)"/>
      <circle cx="191" cy="103" r="2.5"/>
      <circle cx="341" cy="17" r="2"/>
    </g>
  </svg>
</template>

<style scoped>
.year { overflow: visible; filter: drop-shadow(0 0 18px #ffb34447) drop-shadow(0 3px 8px #13091fc9); }
.halo { filter: drop-shadow(0 0 3px #ffae44) drop-shadow(0 0 7px #ff793b); }
@media (prefers-reduced-motion: no-preference) {
  .glint { transform-box: fill-box; transform-origin: center; animation: glint 3s ease-in-out infinite; }
  .glint:nth-child(2) { animation-delay: -1.5s; }
  .streak { animation: streak 5s ease-in-out infinite; }
  .shine { animation: shine 6s ease-in-out infinite; }
}
@keyframes glint { 50% { transform: scale(.55) rotate(35deg); opacity: .6; } }
@keyframes streak { 0% { stroke-dashoffset: 0; } 65%, 100% { stroke-dashoffset: -670; } }
@keyframes shine { 0% { transform: translateX(0); } 42%, 100% { transform: translateX(680px); } }
</style>
