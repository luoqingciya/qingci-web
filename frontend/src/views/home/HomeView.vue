<script setup lang="ts">
// 经典首页保留轮播和文章入口，门户首页优先展示可搜索的服务目录。
import { computed, defineAsyncComponent, onMounted, onUnmounted, ref, shallowRef, watch } from 'vue'

import { ArrowDown, ArrowRight, ArrowUpRight, BookOpen, CalendarDays, Compass, MessagesSquare } from '@lucide/vue'
import CoverImage from '../../components/CoverImage.vue'
import HomeWidgets from '../../components/HomeWidgets.vue'
import LakeNight from '../../components/LakeNight.vue'
import NewYearLink from '../../components/NewYearLink.vue'
import { homeWidgets } from '../../utils/homeWidgets'
import { heroImageIndexes } from '../../utils/image'
import { setPageMeta } from '../../composables/usePageMeta'
import { fetchPosts } from '../../api/blog'
import type { PostBrief } from '../../api/types'
import SiteFooter from '../../components/SiteFooter.vue'
import SiteHeader from '../../components/SiteHeader.vue'
import { useSiteStore } from '../../stores/site'
import { formatDate } from '../../utils/format'
import { areaUrl, postUrl } from '../../utils/nav'

const PortalDirectory = defineAsyncComponent(() => import('../../components/PortalDirectory.vue'))

// 规划书 7.2：轮播间隔 5–8 秒，取 6 秒
const ROTATE_INTERVAL_MS = 6000
const LATEST_COUNT = 5

const site = useSiteStore()
const activeIndex = ref(0)
const previousIndex = ref(-1)

const heroImages = computed(() => site.config?.hero_images ?? [])
const defaultNight = computed(() => !heroImages.value.length && !site.backgroundReady)
const siteName = computed(() => site.config?.site_name ?? '清辞')
const tagline = computed(() => site.config?.tagline ?? '')

watch([siteName,tagline, () => site.config?.sharing], () => {
  setPageMeta({ title:siteName.value, siteName:siteName.value, description:site.config?.sharing?.summary || tagline.value || '写下所思，记录日常。' })
}, { immediate:true })

const hero = ref<HTMLElement>()
const night = ref<InstanceType<typeof LakeNight>>()
let pointer: { x: number, y: number } | undefined
let frame = 0
function followPointer(event: PointerEvent) {
  if (event.pointerType !== 'mouse' || !defaultNight.value || reducedMotion.value) return
  pointer = event.type === 'pointerleave' ? undefined : { x: event.clientX, y: event.clientY }
  if (frame) return
  // 每帧只读一次布局，只更新夜景图层，避免导航和文字跟着重新计算样式。
  frame = requestAnimationFrame(() => {
    frame = 0
    const scene = night.value?.$el as HTMLElement | undefined
    if (!scene) return
    const rect = scene.getBoundingClientRect()
    const x = pointer ? ((pointer.x - rect.left) / rect.width - .5) * 18 : 0
    const y = pointer ? ((pointer.y - rect.top) / rect.height - .5) * 12 : 0
    scene.style.setProperty('--look-x', x + 'px')
    scene.style.setProperty('--look-y', y + 'px')
  })
}
const portalMode = computed(() => site.modulesReady && site.modules.enable_portal && site.modules.home_mode === 'portal')
const blogEnabled = computed(() => site.modulesReady && site.modules.enable_blog)
const shareHome = areaUrl('share', '/')
const blogHome = areaUrl('blog', '/')

const manuallyPaused = ref(false)
const motionPreference = window.matchMedia('(prefers-reduced-motion: reduce)')
const reducedMotion = ref(motionPreference.matches)
const inView = ref(true)
const autoplay = computed(() => !manuallyPaused.value && !reducedMotion.value && inView.value)
const imageIndexes = computed(() => heroImageIndexes(
  heroImages.value.length, activeIndex.value, previousIndex.value, autoplay.value,
))
let heroObserver: IntersectionObserver | undefined
let mounted = false
let rotateTimer: number | undefined

function stopRotation(): void {
  if (rotateTimer !== undefined) {
    window.clearInterval(rotateTimer)
    rotateTimer = undefined
  }
}

function startRotation(): void {
  stopRotation()
  if (!mounted || heroImages.value.length < 2 || !autoplay.value || document.hidden) return
  rotateTimer = window.setInterval(() => {
    showImage((activeIndex.value + 1) % heroImages.value.length)
  }, ROTATE_INTERVAL_MS)
}

function showImage(index: number): void {
  if (activeIndex.value === index) return
  previousIndex.value = activeIndex.value
  activeIndex.value = index
}

function selectImage(index: number): void {
  showImage(index)
  // 手动选中的画面保持不动，除非用户明确继续轮播。
  manuallyPaused.value = true
}

function onMotionChange(event: MediaQueryListEvent): void {
  reducedMotion.value = event.matches
}

onMounted(() => {
  mounted = true
  motionPreference.addEventListener('change', onMotionChange)
  document.addEventListener('visibilitychange', startRotation)
  if (hero.value && 'IntersectionObserver' in window) {
    heroObserver = new IntersectionObserver(([entry]) => {
      if (entry) inView.value = entry.isIntersecting
    })
    heroObserver.observe(hero.value)
  }
  startRotation()
})

const latest = shallowRef<PostBrief[]>([])
const totalPosts = ref(0)
const widgets = computed(() => site.config
  ? homeWidgets(site.config.theme?.home_widgets, blogEnabled.value && totalPosts.value > 0)
  : [])
const latestLoading = ref(false)
const latestFailed = ref(false)
let latestRequest: AbortController | undefined
async function loadLatest() {
  latestRequest?.abort()
  latestFailed.value = false
  latestLoading.value = blogEnabled.value
  if (!blogEnabled.value) {
    totalPosts.value = 0
    latest.value = []
    return
  }
  latestRequest = new AbortController()
  const { signal } = latestRequest
  try {
    const data = await fetchPosts({ page: 1, page_size: LATEST_COUNT }, signal)
    if (!signal.aborted) {
      latest.value = data.items
      totalPosts.value = data.total
    }
  } catch {
    if (!signal.aborted) latestFailed.value = true
  } finally {
    if (!signal.aborted) latestLoading.value = false
  }
}
watch(blogEnabled, loadLatest, { immediate: true })

// 配置异步到达或图片数量变化时，重置轮播
watch(heroImages, () => {
  activeIndex.value = 0
  previousIndex.value = -1
  startRotation()
})
watch(autoplay, startRotation, { flush: 'sync' })

onUnmounted(() => {
  mounted = false
  latestRequest?.abort()
  heroObserver?.disconnect()
  cancelAnimationFrame(frame)
  stopRotation()
  motionPreference.removeEventListener('change', onMotionChange)
  document.removeEventListener('visibilitychange', startRotation)
})
</script>

<template>
  <div class="home public-site">
    <section ref="hero" class="hero" @pointermove="followPointer" @pointerleave="followPointer"
      :class="{ 'hero--plain': !heroImages.length, 'hero--portal': portalMode, 'hero--night': defaultNight, 'hero--widgets': widgets.length }">
      <!-- 背景：多张图交叉淡入；无图时用渐变兜底 -->
      <div
        v-for="(url, index) in heroImages"
        :key="index"
        class="hero__bg"
        :class="{ 'is-active': index === activeIndex }"
        aria-hidden="true"
      >
        <img v-if="imageIndexes.has(index)" alt="" :fetchpriority="index === activeIndex ? 'high' : 'low'" :src="url" />
      </div>
      <LakeNight v-if="defaultNight" ref="night" />
      <div v-else-if="!heroImages.length" class="hero__bg hero__bg--fallback is-active" />
      <div class="hero__overlay" />

      <!-- 全站统一导航：浮在 hero 大图上方。area 必须是 home（首页属 home 区域），
           传错会让「文章/归档」被当成同区域而用相对路径 → 高亮错位、归档 404 -->
      <SiteHeader area="home" floating class="hero__header" />

      <div class="hero__content">
        <NewYearLink :in-view="inView" />
        <h1 class="hero__title">{{ siteName }}</h1>
        <p v-if="tagline || !heroImages.length" class="hero__tagline">{{ tagline || '写下所思，记录日常。' }}</p>

        <div class="hero__actions" :aria-busy="!site.modulesReady">
          <template v-if="portalMode">
            <a class="button button--primary" href="#portal-launchpad"><Compass :size="18" aria-hidden="true" />浏览服务</a>
            <a v-if="blogEnabled" class="hero__secondary" :href="blogHome">阅读文章 <ArrowRight :size="17" aria-hidden="true" /></a>
            <RouterLink v-else class="hero__secondary" to="/about">关于我 <ArrowRight :size="17" aria-hidden="true" /></RouterLink>
          </template>
          <template v-else-if="site.modulesReady">
            <a v-if="blogEnabled" class="button button--primary" :href="blogHome"><BookOpen :size="18" aria-hidden="true" />阅读文章</a>
            <a v-else-if="site.modules.enable_share" class="button button--primary" :href="shareHome"><MessagesSquare :size="18" aria-hidden="true" />查看动态</a>
            <RouterLink v-else-if="site.modules.enable_portal" class="button button--primary" to="/portal"><Compass :size="18" aria-hidden="true" />浏览服务</RouterLink>
            <RouterLink class="hero__secondary" to="/about">关于我 <ArrowRight :size="17" aria-hidden="true" /></RouterLink>
          </template>
        </div>

        <div v-if="heroImages.length > 1" class="hero__controls">
          <div class="hero__dots" role="group" aria-label="背景图选择" @focusin="manuallyPaused = true">
            <button
              v-for="(_, index) in heroImages"
              :key="index"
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
      <HomeWidgets v-if="widgets.length" :widgets="widgets" :posts="latest" :total="totalPosts" :in-view="inView" />
      <a v-if="!portalMode && blogEnabled && latest.length" class="hero__more" href="#latest">向下阅读 <ArrowDown :size="15" aria-hidden="true" /></a>
    </section>

    <section v-if="portalMode" id="portal-launchpad" class="latest">
      <PortalDirectory class="latest__inner" compact />
    </section>

    <!-- 最近文章：让访客不必先点进「文章」就能开始读 -->
    <section v-if="blogEnabled && (latest.length || latestLoading || latestFailed)"
      class="latest" id="latest" aria-labelledby="latest-title" :aria-busy="latestLoading">
      <div class="latest__inner">
        <div class="latest__head">
          <h2 id="latest-title" class="latest__title">最近写下</h2>
          <a class="latest__more" :href="blogHome">全部文章 <ArrowRight :size="16" aria-hidden="true" /></a>
        </div>
        <div v-if="latestLoading" class="latest__placeholder" role="status" aria-label="正在加载文章">
          <span /><span /><span />
        </div>
        <div v-else-if="latestFailed" class="latest__error" role="status">
          暂时无法加载文章
          <button type="button" class="link" @click="loadLatest">重试</button>
        </div>
        <ul v-else class="latest__list">
          <li v-for="post in latest" :key="post.id" class="post-row">
            <a class="post-row__link" :href="postUrl(post.slug)" :aria-labelledby="'latest-' + post.id">
              <CoverImage v-if="post.cover" class="post-row__cover" :src="post.cover" :alt="post.title"
                aria-hidden="true" ratio="4 / 3" sizes="(max-width: 48rem) 23vw, 168px" />
              <div class="post-row__text">
                <div class="post-row__meta">
                  <time class="post-row__date" :datetime="post.published_at ?? ''">
                    <CalendarDays :size="14" aria-hidden="true" />{{ formatDate(post.published_at) }}
                  </time>
                  <span v-if="post.category" class="post-row__category">{{ post.category.name }}</span>
                </div>
                <h3 class="post-row__title" :id="'latest-' + post.id">{{ post.title }}</h3>
                <p v-if="post.summary" class="post-row__summary">{{ post.summary }}</p>
              </div>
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
  opacity: 0;
  transition: opacity 1.2s ease;
}

.hero__bg img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  pointer-events: none;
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
  font-size: var(--text-xs);
  letter-spacing: .08em;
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
    rgba(10, 8, 18, 0.65) 0%,
    rgba(10, 8, 18, 0.56) 45%,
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
  .hero__title, .hero__tagline, .hero__actions, .hero__controls { animation:hero-enter .42s var(--ease-out) backwards; }
  .hero__tagline { animation-delay:.05s; }
  .hero__actions { animation-delay:.10s; }
  .hero__controls { animation-delay:.15s; }
}

@keyframes hero-enter {
  from {
    opacity: 0;
    transform: translateY(9px);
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
  max-width: min(100%, 34rem);
  overflow-wrap: anywhere;
  text-wrap: balance;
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
  min-height: 2.8rem;
}

.hero__actions .button {
  gap: .65rem;
  min-height: 2.8rem;
  border-radius: var(--radius-pill);
  padding: 0.68rem 1.75rem;
  font-size: var(--text-base);
}

.hero__secondary,
.hero__more,
.latest__more {
  display: inline-flex;
  align-items: center;
  gap: .45rem;
  min-height: 2.75rem;
}

.hero__secondary {
  padding: .4rem 1.15rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-pill);
  background: #090d187a;
  font-size: var(--text-base);
  font-weight: 500;
  color: #f6f5f1;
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
  width: 2.75rem;
  height: 2.75rem;
  padding: 0;
  flex-shrink: 0;
}

.hero__dot-mark {
  width: 0.45rem;
  height: 0.45rem;
}

.hero__pause {
  min-height: 2.75rem;
  font-size: var(--text-xs);
}

.hero--night .hero__title { filter: drop-shadow(0 4px 24px #ffda8a1a); }
.hero--night .hero__tagline { color: var(--color-text-secondary); letter-spacing: .16em; }
.hero--night .hero__content { padding-block: 6.5rem 9rem; }
.hero--night.hero--portal .hero__content { padding-block: 5.5rem 5rem; }
.hero--portal { min-height: clamp(400px, 51dvh, 570px); }
.hero--portal .hero__content { padding: 6rem 1rem 2.4rem; }
.hero--portal .hero__title { font-size: clamp(2.85rem, 6vw, 5rem); }
.hero--portal .hero__tagline { margin-top: .45rem; }
.hero--portal .hero__actions { margin-top: 1.5rem; }
.hero--portal .hero__actions .button { padding: .55rem 1.2rem; }
.hero--portal .hero__controls { margin-top: 1rem; }
#portal-launchpad { scroll-margin-top: 1rem; margin-bottom: .75rem; }

/* ---------- 最近文章 ---------- */
.latest {
  width: min(var(--content-max), calc(100% - 2rem));
  margin: 1.25rem auto 3rem;
}

.latest__inner {
  min-width: 0;
}

.latest__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-3);
  margin-bottom: var(--space-5);
}

.latest__title {
  margin: 0;
  font-weight: 600;
}

.latest__more {
  flex: none;
  font-size: var(--text-sm);
  color: var(--color-text-muted);
}

.latest__more:hover {
  color: var(--color-accent);
}

.latest__error {
  color: var(--color-text-muted);
}

.latest__error .link {
  min-height: 2.75rem;
}

.latest__placeholder {
  display: grid;
  gap: 1rem;
  min-height: 9rem;
  align-content: center;
  padding-inline: var(--space-5);
  border-radius: var(--radius-md);
  background: var(--color-canvas);
}

.latest__placeholder span {
  height: .8rem;
  border-radius: var(--radius-sm);
  background: var(--color-border-soft);
}

.latest__placeholder span:first-child { width: 7rem; }
.latest__placeholder span:nth-child(2) { width: 55%; }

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

.post-row__link {
  display: flex;
  align-items: center;
  position: relative;
  gap: var(--space-5);
  width: 100%;
  min-width: 0;
  padding: var(--space-5) var(--space-6);
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-md);
  background: var(--color-canvas);
  transition: transform .2s var(--ease-out), border-color .2s, background-color .2s;
}

.post-row__cover {
  flex: none;
  width: min(29%, 10rem);
  border-radius: var(--radius-sm);
}

.post-row__text {
  display: grid;
  align-content: start;
  align-self: stretch;
  gap: var(--space-2);
  flex: 1;
  min-width: 0;
  grid-template-columns: minmax(0, 1fr);
}

.post-row__meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: .25rem .85rem;
  padding-right: 1.6rem;
  font-size: var(--text-xs);
  color: var(--color-text-muted);
  font-variant-numeric: tabular-nums;
}

.post-row__date {
  display: inline-flex;
  align-items: center;
  gap: .4rem;
  white-space: nowrap;
}

.post-row__category {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--color-accent);
}

.post-row__title {
  margin: 0;
  font-size: var(--text-lg);
  font-weight: 600;
  line-height: 1.45;
  color: var(--color-text);
  transition: color .18s;
}

.post-row__summary {
  margin: 0;
  font-size: var(--text-sm);
  color: var(--color-text-secondary);
  line-height: 1.75;
  overflow: hidden;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  line-clamp: 2;
  -webkit-box-orient: vertical;
}

.post-row__arrow {
  position: absolute;
  top: 1.35rem;
  right: 1.35rem;
  color: var(--color-accent);
}

.post-row__link:is(:hover, :focus-visible) {
  border-color: var(--color-accent-border);
  background: var(--color-surface-soft);
}

.post-row__link:is(:hover, :focus-visible) .post-row__title {
  color: var(--color-accent);
}

@media (min-width: 48rem) {
  .post-row:first-child:nth-last-child(odd) {
    grid-column: 1 / -1;
  }

  .post-row:first-child:nth-last-child(odd) .post-row__link {
    padding: var(--space-6) var(--space-8);
    border-radius: var(--radius-lg);
  }

  .post-row:first-child:nth-last-child(odd) .post-row__title {
    font-size: var(--text-xl);
  }
}

@media (max-width: 48rem) {
  .hero { min-height: 83svh; }
  .hero--portal { min-height: clamp(320px, 40dvh, 420px); }
  .hero--portal .hero__content { padding: 5rem .9rem 1.7rem; }
  .hero:not(.hero--portal) .hero__title { font-size: clamp(2.8rem, 13vw, 4rem); }
  .hero__actions { gap: .6rem; }
  .hero__secondary { padding-inline: .8rem; }
  .hero__actions .button { padding-inline: 1.1rem; }
  .hero--night .hero__content { padding: 8rem .8rem 6rem; }
  .hero--night.hero--portal .hero__content { padding-block: 7rem 4rem; }
  .latest__list { grid-template-columns: minmax(0, 1fr); }
  .post-row__link { gap: var(--space-3); padding: var(--space-5); }
  .post-row__cover { width: 23%; }
}

.hero.hero--widgets .hero__content { padding-bottom: 2.4rem; }
.hero--portal :deep(.widgets) { margin-bottom: 1rem; }
@media (max-width: 48rem) {
  /* 短屏挂件占用额外高度时，给标题上方的月亮留出独立空间。 */
  .hero--widgets.hero--night :deep(.moon) {
    top: 6.2rem;
    left: 80%;
    width: 5.6rem;
  }
  .hero--widgets.hero--night .hero__content { padding-top: 8rem; }
}
@media (prefers-reduced-motion: no-preference) {
  .hero__secondary svg, .latest__more svg, .post-row__arrow { transition: transform .2s var(--ease-out); }
  .hero__secondary:hover svg, .latest__more:hover svg { transform: translateX(4px); }
  .post-row__link:is(:hover, :focus-visible) .post-row__arrow { transform: translate(2px, -2px); }
  .hero__more svg { animation: invite 1.6s ease-in-out 2; }
  .latest__placeholder { animation: hero-enter .2s .18s backwards; }
  @media (hover: hover) {
    .post-row__link:hover { transform: translateY(-2px); }
  }
  @supports (animation-timeline: view()) {
    .post-row {
      animation: hero-enter linear both;
      animation-timeline: view();
      animation-range: entry 0% entry 35%;
    }
    .post-row:focus-within { animation: none; }
  }
}
@keyframes invite { 50% { transform: translateY(4px); } }
</style>
