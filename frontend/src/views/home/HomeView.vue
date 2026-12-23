<script setup lang="ts">
// 经典首页保留轮播和文章入口，门户首页优先展示可搜索的服务目录。
import { computed, defineAsyncComponent, onMounted, onUnmounted, ref, watch } from 'vue'

import { ArrowDown, ArrowRight, ArrowUpRight, BookOpen, Compass, MessagesSquare } from '@lucide/vue'
import LakeNight from '../../components/LakeNight.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { fetchPosts } from '../../api/blog'
import type { PostBrief } from '../../api/types'
import SiteFooter from '../../components/SiteFooter.vue'
import SiteHeader from '../../components/SiteHeader.vue'
import { useSiteStore } from '../../stores/site'
import { formatDate } from '../../utils/format'
import { areaUrl } from '../../utils/nav'

const PortalDirectory = defineAsyncComponent(() => import('../../components/PortalDirectory.vue'))

// 规划书 7.2：轮播间隔 5–8 秒，取 6 秒
const ROTATE_INTERVAL_MS = 6000
const LATEST_COUNT = 5

const site = useSiteStore()
const activeIndex = ref(0)

const heroImages = computed(() => site.config?.hero_images ?? [])
const defaultNight = computed(() => !heroImages.value.length && !site.config?.theme?.background_image)
const siteName = computed(() => site.config?.site_name ?? '清辞')
const tagline = computed(() => site.config?.tagline ?? '')

watch([siteName,tagline,heroImages], () => {
  setPageMeta({ title:siteName.value, siteName:siteName.value, description:tagline.value || '写下所思，记录日常。', image:heroImages.value[0] })
}, { immediate:true })

const latest = ref<PostBrief[]>([])
let frame = 0
function followPointer(event: PointerEvent) {
  if (event.pointerType !== 'mouse' || !defaultNight.value || reducedMotion.value) return
  const hero = event.currentTarget as HTMLElement
  cancelAnimationFrame(frame)
  frame = requestAnimationFrame(() => {
    const rect = hero.getBoundingClientRect()
    const reset = event.type === 'pointerleave'
    hero.style.setProperty('--look-x', (reset ? 0 : (event.clientX / rect.width - .5) * 18) + 'px')
    hero.style.setProperty('--look-y', (reset ? 0 : ((event.clientY - rect.top) / rect.height - .5) * 12) + 'px')
  })
}
const portalMode = computed(() => site.modulesReady && site.modules.enable_portal && site.modules.home_mode === 'portal')
const blogEnabled = computed(() => site.modulesReady && site.modules.enable_blog)
const shareHome = areaUrl('share', '/')
const blogHome = areaUrl('blog', '/')

const manuallyPaused = ref(false)
const reducedMotion = ref(false)
let mounted = false
let motionPreference: MediaQueryList | undefined
let rotateTimer: number | undefined

function stopRotation(): void {
  if (rotateTimer !== undefined) {
    window.clearInterval(rotateTimer)
    rotateTimer = undefined
  }
}

function startRotation(): void {
  stopRotation()
  if (!mounted || heroImages.value.length < 2 || manuallyPaused.value ||
      reducedMotion.value || document.hidden) return
  rotateTimer = window.setInterval(() => {
    activeIndex.value = (activeIndex.value + 1) % heroImages.value.length
  }, ROTATE_INTERVAL_MS)
}

function selectImage(index: number): void {
  activeIndex.value = index
  // 手动选中的画面保持不动，除非用户明确继续轮播。
  manuallyPaused.value = true
}

function onMotionChange(event: MediaQueryListEvent): void {
  reducedMotion.value = event.matches
}

function postUrl(slug: string): string {
  return areaUrl('blog', `/${slug}`)
}

/** hero 背景图按需挂载：只给当前张与前后相邻张返回 url。
 *
 * 背景图不受 loading="lazy" 控制，若所有图层都绑 url，
 * 浏览器会在首屏并发拉取全部大图，带宽与 LCP 都受影响。
 * 相邻张提前挂上是为了交叉淡入前就绪，轮播切换不闪白。
 */
function heroBackgroundUrl(index: number): string {
  const images = heroImages.value
  const count = images.length
  if (!count) return ''
  const distance = (index - activeIndex.value + count) % count
  if (distance === 0 || distance === 1 || distance === count - 1) {
    return `url(${images[index]})`
  }
  return ''
}

onMounted(() => {
  mounted = true
  motionPreference = window.matchMedia('(prefers-reduced-motion: reduce)')
  reducedMotion.value = motionPreference.matches
  motionPreference.addEventListener('change', onMotionChange)
  document.addEventListener('visibilitychange', startRotation)

  startRotation()
})

// 模块开关与站点外观并行加载。开关确认前不请求文章，关闭时丢弃未完成的请求。
watch(blogEnabled, async (enabled, _, onCleanup) => {
  latest.value = []
  if (!enabled) return
  let active = true
  onCleanup(() => { active = false })
  try {
    const data = await fetchPosts({ page: 1, page_size: LATEST_COUNT })
    if (active) latest.value = data.items
  } catch {
    // 首页仍可访问，文章列表页会提供重试入口。
  }
}, { immediate: true })

// 配置异步到达或图片数量变化时，重置轮播
watch(heroImages, () => {
  activeIndex.value = 0
  startRotation()
})
watch([manuallyPaused, reducedMotion], startRotation, { flush: 'sync' })

onUnmounted(() => {
  mounted = false
  cancelAnimationFrame(frame)
  stopRotation()
  motionPreference?.removeEventListener('change', onMotionChange)
  document.removeEventListener('visibilitychange', startRotation)
})
</script>

<template>
  <div class="home public-site">
    <section class="hero" @pointermove="followPointer" @pointerleave="followPointer" :class="{ 'hero--plain': !heroImages.length, 'hero--portal': portalMode, 'hero--night': defaultNight }">
      <!-- 背景：多张图交叉淡入；无图时用渐变兜底 -->
      <div
        v-for="(image, index) in heroImages"
        :key="image"
        class="hero__bg"
        :class="{ 'is-active': index === activeIndex }"
        :style="{ backgroundImage: heroBackgroundUrl(index) }"
      />
      <LakeNight v-if="defaultNight" />
      <div v-else-if="!heroImages.length" class="hero__bg hero__bg--fallback is-active" />
      <div class="hero__overlay" />

      <!-- 全站统一导航：浮在 hero 大图上方。area 必须是 home（首页属 home 区域），
           传错会让「文章/归档」被当成同区域而用相对路径 → 高亮错位、归档 404 -->
      <SiteHeader area="home" floating class="hero__header" />

      <div class="hero__content">
        <h1 class="hero__title">{{ siteName }}</h1>
        <p v-if="tagline || !heroImages.length" class="hero__tagline">{{ tagline || '写下所思，记录日常。' }}</p>

        <div v-if="site.modulesReady" class="hero__actions">
          <template v-if="portalMode">
            <a class="button button--primary" href="#portal-launchpad"><Compass :size="18" aria-hidden="true" />浏览服务</a>
            <a v-if="blogEnabled" class="hero__secondary" :href="blogHome">阅读文章 <ArrowRight :size="17" aria-hidden="true" /></a>
            <RouterLink v-else class="hero__secondary" to="/about">关于我 <ArrowRight :size="17" aria-hidden="true" /></RouterLink>
          </template>
          <template v-else>
            <a v-if="blogEnabled" class="button button--primary" :href="blogHome"><BookOpen :size="18" aria-hidden="true" />阅读文章</a>
            <a v-else-if="site.modules.enable_share" class="button button--primary" :href="shareHome"><MessagesSquare :size="18" aria-hidden="true" />查看动态</a>
            <RouterLink v-else-if="site.modules.enable_portal" class="button button--primary" to="/portal"><Compass :size="18" aria-hidden="true" />浏览服务</RouterLink>
            <RouterLink class="hero__secondary" to="/about">关于我 <ArrowRight :size="17" aria-hidden="true" /></RouterLink>
          </template>
        </div>

        <div v-if="heroImages.length > 1" class="hero__controls">
          <div class="hero__dots" role="group" aria-label="背景图选择">
            <button
              v-for="(image, index) in heroImages"
              :key="image"
              class="hero__dot"
              :class="{ 'is-active': index === activeIndex }"
              type="button"
              :aria-label="`切换到第 ${index + 1} 张背景图`"
              :aria-pressed="index === activeIndex"
              @click="selectImage(index)"
            >
              <span class="hero__dot-mark" aria-hidden="true" />
            </button>
          </div>
          <button
            class="button hero__pause"
            type="button"
            :disabled="reducedMotion"
            @click="manuallyPaused = !manuallyPaused"
          >
            {{ reducedMotion ? '自动轮播已关闭' : manuallyPaused ? '继续轮播' : '暂停轮播' }}
          </button>
        </div>
      </div>
      <a v-if="!portalMode && blogEnabled && latest.length" class="hero__more" href="#latest">向下阅读 <ArrowDown :size="15" aria-hidden="true" /></a>
    </section>

    <section v-if="portalMode" id="portal-launchpad" class="latest">
      <PortalDirectory class="latest__inner" compact />
    </section>

    <!-- 最近文章：让访客不必先点进「文章」就能开始读 -->
    <section v-if="latest.length && blogEnabled" class="latest" id="latest">
      <div class="latest__inner">
        <div class="latest__head">
          <h2 class="latest__title">最近写下</h2>
          <a class="latest__more" :href="blogHome">全部文章 <ArrowRight :size="16" aria-hidden="true" /></a>
        </div>
        <ul class="latest__list">
          <li v-for="post in latest" :key="post.id" class="post-row">
            <a class="post-row__link" :href="postUrl(post.slug)">
              <div class="post-row__meta">
                <time class="post-row__date" :datetime="post.published_at ?? ''">
                  {{ formatDate(post.published_at) }}
                </time>
                <span v-if="post.category" class="post-row__category">· {{ post.category.name }}</span>
              </div>
              <span class="post-row__title">{{ post.title }}</span>
              <span v-if="post.summary" class="post-row__summary">{{ post.summary }}</span>
              <ArrowUpRight class="post-row__arrow" :size="19" aria-hidden="true" />
            </a>
          </li>
        </ul>
      </div>
    </section>

    <SiteFooter :config="site.config" />
  </div>
</template>

<style scoped>
.home {
  display: flex;
  flex-direction: column;
  min-height: 100vh;
}

/* min-height 的 flex 容器不会自动把最后一个子元素推到底：
   「最近写下」为空（还没发文章）时，内容只有 hero + 页脚，
   不足 100vh 的部分会全部留在页脚下方，页脚看起来悬在半空。
   margin-top: auto 把剩余空间让到页脚之上，无文章时它贴住视口底部；
   有文章时页面超过 100vh，这条规则不产生任何视觉差异。 */
.home > :deep(.footer) {
  margin-top: auto;
}

/* 经典模式保留大图，门户模式为服务入口留出首屏空间。 */
.hero {
  position: relative;
  display: flex;
  flex-direction: column;
  justify-content: center;
  min-height: 86svh;
  overflow: clip;
}

.hero__bg {
  position: absolute;
  inset: 0;
  background-position: center;
  background-size: cover;
  opacity: 0;
  transition: opacity 1.2s ease;
}

.hero__bg.is-active {
  opacity: 1;
}

/* 没有自定义大图时整段透明，露出全局的夜空背景。
   首页曾经叠了两层深色（兜底渐变 + overlay），实测亮度 0.012、
   近黑像素 98%——就是用户说的「全黑」。 */
.hero__bg--fallback {
  background: radial-gradient(ellipse at 50% 45%, var(--color-accent-soft), transparent 54%);
}

.hero__more {
  z-index: 2;
  position: absolute;
  bottom: 1rem;
  align-self: center;
  padding: var(--space-2) var(--space-4);
  color: var(--color-text-secondary);
  font-size: var(--text-sm);
}
.hero__more:hover { color: var(--color-accent); }



.hero__overlay {
  position: absolute;
  inset: 0;
  background: var(--hero-overlay);
}

/* 没有照片时不需要压暗：没有它，夜空背景的粉蓝柔光才看得见 */
.hero--plain .hero__overlay {
  display: none;
}

/* 有照片时保留压暗，否则文字会糊在照片上 */
.hero:not(.hero--plain) .hero__overlay {
  background: linear-gradient(
    180deg,
    rgba(10, 8, 18, 0.55) 0%,
    rgba(10, 8, 18, 0.35) 45%,
    rgba(10, 8, 18, 0.92) 100%
  );
}

/* 有照片时底部渐隐，避免照片下沿出现一条生硬的分界线。
   无照片时不加：夜空背景本身已经是连续的，再压一层只会在 hero 与
   内容区之间留下一条比背景更黑的横带（实测观感很突兀）。 */
.hero:not(.hero--plain)::after {
  content: '';
  position: absolute;
  right: 0;
  bottom: 0;
  left: 0;
  height: 8rem;
  background: linear-gradient(180deg, transparent, rgba(10, 8, 18, 0.75));
  pointer-events: none;
}

.hero__content {
  position: relative;
  z-index: 1;
  display: flex;
  flex: 1;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  /* 顶部多留一点，避免标题撞上悬浮导航（导航是 absolute，不占流） */
  padding: 7rem 1.5rem 6rem;
  text-align: center;
}

.hero__title {
  margin: 0;
  font-size: clamp(3.25rem, 8vw, 6.25rem);
  font-weight: 700;
  letter-spacing: -0.04em;
  /* 渐变文字需要为 q、g 等字母的下伸部预留绘制空间。 */
  line-height: 1.32;
  max-width: 100%;
  overflow-wrap: anywhere;
  /* 主色渐变文字；照片模式下退回白色，避免叠在照片上看不清 */
  background: var(--gradient-accent);
  -webkit-background-clip: text;
  background-clip: text;
  color: transparent;
}

@media (prefers-reduced-motion: no-preference) {
  .hero__title, .hero__tagline, .hero__actions, .hero__controls { animation:hero-enter .62s var(--ease-out) backwards; }
  .hero__tagline { animation-delay:.08s; }
  .hero__actions { animation-delay:.16s; }
  .hero__controls { animation-delay:.22s; }
}

@keyframes hero-enter {
  from {
    opacity: 0;
    transform: translateY(14px);
  }
  to {
    opacity: 1;
    transform: translateY(0);
  }
}

.hero:not(.hero--plain) .hero__title {
  background: none;
  color: #fff;
  -webkit-text-fill-color: #fff;
  text-shadow: 0 2px 28px rgba(0, 0, 0, 0.45);
}

.hero__tagline {
  margin: .65rem 0 0;
  max-width: 34rem;
  font-size: clamp(0.9375rem, 1.6vw, 1.0625rem);
  line-height: 1.8;
  color: var(--color-text-muted);
  letter-spacing: 0.06em;
}

/* 照片模式下 tagline 压在照片上，需要提亮 */
.hero:not(.hero--plain) .hero__tagline {
  color: rgba(255, 255, 255, 0.86);
}

.hero__actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: center;
  gap: var(--space-5);
  margin-top: var(--space-8);
}

.hero__actions .button {
  padding: 0.68rem 1.75rem;
  font-size: var(--text-base);
}

.hero__secondary {
  padding: 0.4rem 0.25rem;
  font-size: var(--text-base);
  font-weight: 500;
  color: var(--color-text-secondary);
  transition:
    color 0.18s var(--ease-out),
    transform 0.18s var(--ease-out);
}

.hero__secondary:hover {
  color: var(--color-accent);
}

/* 首页导航：SiteHeader 以 floating 模式绝对定位在 hero 顶部 */
.hero__header {
  z-index: 2;
}

.hero__controls {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 0.5rem;
  margin-top: 2.5rem;
  max-width: 100%;
}

.hero__dots {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  max-width: 100%;
}

.hero__dot {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 2.5rem;
  height: 2.5rem;
  padding: 0;
  flex-shrink: 0;
}

.hero__dot-mark {
  width: 0.45rem;
  height: 0.45rem;
}

.hero__pause {
  min-height: 2.5rem;
  font-size: var(--text-xs);
}

/* ---------- 最近文章 ---------- */
.latest {
  width: 100%;
  max-width: var(--content-max);
  margin: 1.25rem auto 3rem;
  padding: 0 1rem;
}

.latest__inner {
  min-width:0;
}

.latest__head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: var(--space-4);
  margin-bottom: var(--space-5);
}

.latest__title {
  margin: 0;
  font-size: var(--text-xl);
  font-weight: 600;
  letter-spacing: -0.01em;
}

.latest__more {
  font-size: var(--text-sm);
  color: var(--color-text-muted);
}

.latest__more:hover {
  color: var(--color-accent);
}

.latest__list {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--grid-gutter);
  margin: 0;
  padding: 0;
  list-style: none;
}

.post-row {
  display: flex;
}

/* 总数为奇数时首篇跨两列作为编辑精选头条，偶数时保持对称双列避免末行孤卡 */
.post-row:first-child:nth-last-child(odd) {
  grid-column: 1 / -1;
}

.post-row__link {
  display: flex;
  flex-direction: column;
  justify-content: space-between;
  gap: var(--space-2);
  width: 100%;
  padding: var(--space-5) var(--space-6);
  border-radius: var(--radius-md);
  background: var(--color-sheen);
  transition:
    transform 0.2s var(--ease-out),
    border-color 0.2s var(--ease-out),
    box-shadow 0.2s var(--ease-out),
    background-color 0.2s var(--ease-out);
}

.post-row:first-child:nth-last-child(odd) .post-row__link {
  padding: var(--space-6) var(--space-8);
  border-radius: var(--radius-lg);
}

.post-row__link:hover {
  transform: translateY(-2px);
  background: var(--color-surface-soft);
}

.post-row__meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2);
  font-size: var(--text-sm);
  color: var(--color-text-dim);
  font-variant-numeric: tabular-nums;
}

.post-row__date {
  color: inherit;
}

.post-row__category {
  color: var(--color-text-muted);
}

.post-row__title {
  flex: 1;
  min-width: 0;
  font-size: var(--text-lg);
  font-weight: 600;
  line-height: 1.45;
  letter-spacing: -0.01em;
  color: var(--color-text);
  transition: color 0.18s var(--ease-out);
}

.post-row:first-child:nth-last-child(odd) .post-row__title {
  font-size: var(--text-xl);
}

.post-row__link:hover .post-row__title {
  color: var(--color-accent);
}

.hero--portal { min-height: clamp(400px, 51dvh, 570px); }
.hero--portal .hero__content { padding: 6rem 1rem 2.4rem; }
.hero--portal .hero__title { font-size: clamp(2.85rem, 6vw, 5rem); }
.hero--portal .hero__tagline { margin-top: .45rem; }
.hero--portal .hero__actions { margin-top: 1.5rem; }
.hero--portal .hero__actions .button { padding: .55rem 1.2rem; }
.hero--portal .hero__controls { margin-top: 1rem; }
#portal-launchpad { scroll-margin-top: 1rem; margin-bottom: .75rem; }
.post-row__title, .hero__tagline { overflow-wrap: anywhere; }

@media (max-width: 48rem) {
  .hero {
    min-height: 83svh;
  }

  .hero--portal { min-height: clamp(320px, 40dvh, 420px); }
  .hero--portal .hero__content { padding: 5rem .9rem 1.7rem; }
  .hero:not(.hero--portal) .hero__title { font-size: clamp(2.8rem, 13vw, 4rem); }
  .latest {
    padding: 0 var(--space-2);
  }


  .latest__list {
    grid-template-columns: 1fr;
  }
}

@media (max-width: 34rem) {
  .post-row__date {
    white-space: nowrap;
  }

  .post-row__link {
    gap: 0.75rem;
  }
}

.hero--night .hero__title { filter:drop-shadow(0 4px 24px #ffda8a1a); }
.hero--night .hero__tagline { color:var(--color-text-secondary); letter-spacing:.16em; text-wrap:balance; }
.hero--night .hero__content { padding-block:6.5rem 9rem; }
.hero--night.hero--portal .hero__content { padding-block:5.5rem 5rem; }
.hero__actions .button { gap:.65rem; min-height:2.8rem; border-radius:var(--radius-pill); }
.hero__secondary, .hero__more, .latest__more { display:inline-flex; align-items:center; gap:.45rem; min-height:2.75rem; }
.hero__secondary { padding-inline:1.15rem; background:#090d187a; border:1px solid var(--color-border); border-radius:var(--radius-pill); color:#f6f5f1; }
.hero__more { font-size:var(--text-xs); letter-spacing:.08em; }

.latest__head { align-items:center; }
.post-row__link {
  position:relative; justify-content:flex-start;
  background:var(--color-canvas); border:1px solid var(--color-border-soft);
}
.post-row__title { flex:0 1 auto; }
.post-row__summary {
  font-size:var(--text-sm); color:var(--color-text-muted); line-height:1.8;
  overflow:hidden; display:-webkit-box; -webkit-line-clamp:2; -webkit-box-orient:vertical;
}
.post-row__meta { padding-right:1.6rem; }
.post-row__arrow { position:absolute; top:1.35rem; right:1.35rem; color:var(--color-accent); }
.post-row__link:is(:hover,:focus-visible) { border-color:var(--color-accent-border); }
@media(max-width:48rem) {
  .latest { padding-inline:1rem; }
  .hero__actions { gap:.6rem; }
  .hero__secondary { padding-inline:.8rem; }
  .hero__actions .button { padding-inline:1.1rem; }
  .hero--night .hero__content { padding:8rem .8rem 6rem; }
  .hero--night.hero--portal .hero__content { padding-block:7rem 4rem; }
  .post-row:first-child:nth-last-child(odd) .post-row__link { padding:1.25rem; }
  .post-row:first-child:nth-last-child(odd) .post-row__title { font-size:var(--text-lg); }
}
@media(prefers-reduced-motion:no-preference) {
  .hero__secondary svg, .latest__more svg, .post-row__arrow { transition:transform .25s var(--ease-out); }
  .hero__secondary:hover svg, .latest__more:hover svg { transform:translateX(4px); }
  .post-row__link:is(:hover,:focus-visible) .post-row__arrow { transform:translate(3px,-3px); }
  .hero__more svg { animation:invite 1.6s ease-in-out 2; }
  @supports (animation-timeline:view()) {
    .post-row {
      animation:hero-enter linear both;
      animation-timeline:view();
      animation-range:entry 0% entry 70%;
    }
    .post-row:focus-within { animation:none; }
  }
}
@keyframes invite { 50% { transform:translateY(4px); } }
</style>
