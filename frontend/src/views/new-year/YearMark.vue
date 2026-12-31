<template>
  <svg viewBox="-30 -14 490 164" aria-hidden="true" fill="none">
    <defs>
      <linearGradient id="year-gold" x2=".14" y2="1">
        <stop stop-color="#ffda8d" />
        <stop offset=".37" stop-color="#fffae6" />
        <stop offset=".62" stop-color="#ffe2a5" />
        <stop offset="1" stop-color="#da9457" />
      </linearGradient>
      <path id="year-two" d="M8 38C8 19 26 4 51 4C77 4 92 17 92 37C92 63 62 76 18 108H71Q89 108 96 91L99 92L91 122H6V118C49 79 74 65 74 36C74 20 65 8 49 8C32 8 19 18 17 29C34 28 34 50 19 50C12 50 8 45 8 38Z"/>
      <path id="year-star" d="M0 -15Q1 -1 11 0Q1 1 0 15Q-1 1 -11 0Q-1 -1 0 -15Z"/>
    </defs>
    <g fill="url(#year-gold)" stroke="#fff0c2" stroke-width=".6">
      <use href="#year-two"/>
      <path fill-rule="evenodd" d="M159 4C222 4 222 125 159 125C95 125 95 4 159 4ZM159 8C119 8 119 121 159 121C198 121 198 8 159 8Z"/>
      <use href="#year-two" x="213"/>
      <path d="M334 6H424V10C398 54 378 84 378 113C378 128 356 129 358 112C361 85 390 53 414 20H354Q337 20 330 39L327 38Z"/>
    </g>
    <g stroke="#ffda98" stroke-width=".85">
      <path d="M8 93Q-79 131 83 114T376 50Q511 4 429 14"/>
      <path opacity=".55" d="M139 121Q300 92 399 53" />
    </g>
    <g fill="#fff3ce">
      <use href="#year-star" x="159" y="65"/>
      <use href="#year-star" x="63" y="7"/>
      <use href="#year-star" x="399" y="42"/>
      <use href="#year-star" transform="translate(303 94) scale(.55)"/>
      <circle cx="191" cy="98" r="2.8"/>
      <circle cx="21" cy="117" r="2.2"/>
      <circle cx="341" cy="13" r="2"/>
    </g>
  </svg>
</template>
