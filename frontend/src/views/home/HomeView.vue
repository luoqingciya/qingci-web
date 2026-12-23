<script setup lang="ts">
/**
 * 首页（规划书 7.1 / 7.2）：全屏大图轮播 + 站点名/签名 + 导航 + **最近文章**。
 *
 * ## 改版要点（2026-11）
 *
 * 改版前首页是一整屏居中的站名，占 100vh，下方什么都没有——作为「门面」
 * 它只完成了自我介绍，没有给访客任何下一步。现在分两段：
 * 1. **hero**：品牌展示，但补上两个明确出口（读文章 / 关于我）；
 * 2. **最近写下**：一张画布，列出最近 5 篇文章，让访客能直接开始读。
 *
 * hero 高度从 100vh 收到 88vh：留出下沿的一截内容区，暗示「下面还有」，
 * 而不是让人以为页面到此为止。
 *
 * 文章列表失败时**静默降级**——首页不因博客接口不可用而白屏。
 */
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'

import { fetchPosts } from '../../api/blog'
import { fetchPublicPortal, type PortalItem } from '../../api/platform'
import type { PostBrief } from '../../api/types'
import SiteFooter from '../../components/SiteFooter.vue'
import SiteHeader from '../../components/SiteHeader.vue'
import { useSiteStore } from '../../stores/site'
import { formatDate } from '../../utils/format'
import { areaUrl } from '../../utils/nav'

// 规划书 7.2：轮播间隔 5–8 秒，取 6 秒
const ROTATE_INTERVAL_MS = 6000
const LATEST_COUNT = 5

const site = useSiteStore()
const activeIndex = ref(0)

const heroImages = computed(() => site.config?.hero_images ?? [])
const siteName = computed(() => site.config?.site_name ?? '清辞')
const tagline = computed(() => site.config?.tagline ?? '')

const latest = ref<PostBrief[]>([])
const portalCards = ref<PortalItem[]>([])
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

onMounted(async () => {
  mounted = true
  motionPreference = window.matchMedia('(prefers-reduced-motion: reduce)')
  reducedMotion.value = motionPreference.matches
  motionPreference.addEventListener('change', onMotionChange)
  document.addEventListener('visibilitychange', startRotation)

  // 两条请求互不阻塞：站点配置决定外观，文章列表只是内容。
  void site.load().then(async () => {
    startRotation()
    if (site.modules.enable_portal) {
      try {
        const res = await fetchPublicPortal()
        portalCards.value = res.items.slice(0, 8)
      } catch {
        portalCards.value = []
      }
    }
  })
  try {
    const data = await fetchPosts({ page: 1, page_size: LATEST_COUNT })
    latest.value = data.items
  } catch {
    // 首页不因博客接口不可用而报错，静默隐藏该区块
    latest.value = []
  }
})

// 配置异步到达或图片数量变化时，重置轮播
watch(heroImages, () => {
  activeIndex.value = 0
  startRotation()
})
watch([manuallyPaused, reducedMotion], startRotation, { flush: 'sync' })

onUnmounted(() => {
  mounted = false
  stopRotation()
  motionPreference?.removeEventListener('change', onMotionChange)
  document.removeEventListener('visibilitychange', startRotation)
})
</script>

<template>
  <div class="home">
    <section class="hero" :class="{ 'hero--plain': !heroImages.length }">
      <!-- 背景：多张图交叉淡入；无图时用渐变兜底 -->
      <div
        v-for="(image, index) in heroImages"
        :key="image"
        class="hero__bg"
        :class="{ 'is-active': index === activeIndex }"
        :style="{ backgroundImage: heroBackgroundUrl(index) }"
      />
      <div v-if="!heroImages.length" class="hero__bg hero__bg--fallback is-active" />
      <div class="hero__overlay" />

      <!-- 全站统一导航：浮在 hero 大图上方。area 必须是 home（首页属 home 区域），
           传错会让「文章/归档」被当成同区域而用相对路径 → 高亮错位、归档 404 -->
      <SiteHeader area="home" floating class="hero__header" />

      <div class="hero__content">
        <h1 class="hero__title">{{ siteName }}</h1>
        <p v-if="tagline || !heroImages.length" class="hero__tagline">{{ tagline || '写下所思，记录日常。' }}</p>

        <div class="hero__actions">
          <a class="button button--primary" :href="blogHome">阅读文章</a>
          <RouterLink class="hero__secondary" to="/about">关于我 →</RouterLink>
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
      <a v-if="latest.length" class="hero__more" href="#latest">向下阅读 <span aria-hidden="true">↓</span></a>
    </section>

    <!-- 个人服务导航门户（首页模式为 portal 时置顶展示） -->
    <section
      v-if="site.modules.home_mode === 'portal' && site.modules.enable_portal && portalCards.length"
      class="latest"
      id="portal-launchpad"
    >
      <div class="latest__inner">
        <div class="latest__head">
          <h2 class="latest__title">服务导航</h2>
          <RouterLink class="latest__more" to="/portal">全部服务 →</RouterLink>
        </div>
        <div class="launchpad-grid">
          <a
            v-for="item in portalCards"
            :key="item.id"
            class="launchpad-card"
            :href="item.url"
            :target="item.open_in_new_tab ? '_blank' : undefined"
            :rel="item.open_in_new_tab ? 'noopener noreferrer' : undefined"
          >
            <div class="launchpad-card__head">
              <strong>{{ item.name }}</strong>
              <span class="launchpad-card__cat">{{ item.category }}</span>
            </div>
            <p class="launchpad-card__desc">{{ item.description || item.url }}</p>
          </a>
        </div>
      </div>
    </section>

    <!-- 最近文章：让访客不必先点进「文章」就能开始读 -->
    <section v-if="latest.length && site.modules.enable_blog" class="latest" id="latest">
      <div class="latest__inner">
        <div class="latest__head">
          <h2 class="latest__title">最近写下</h2>
          <a class="latest__more" :href="blogHome">全部文章 →</a>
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

/* hero 从 100vh 收到 78vh：下沿露出内容区的一截，暗示「下面还有」。
   88vh 在 900px 高的屏幕上仍会把「最近写下」压到折叠线以下，等于白做。 */
.hero {
  position: relative;
  display: flex;
  flex-direction: column;
  justify-content: center;
  min-height: 82dvh;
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
.hero__more span { margin-left: var(--space-2); }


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
  line-height: 1;
  /* 主色渐变文字；照片模式下退回白色，避免叠在照片上看不清 */
  background: var(--gradient-accent);
  -webkit-background-clip: text;
  background-clip: text;
  color: transparent;
}

@media (prefers-reduced-motion: no-preference) {
  .hero__content {
    animation: hero-enter 0.55s var(--ease-out) both;
  }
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
  margin: 1.25rem 0 0;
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
  padding: var(--space-8);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-xl);
  background: var(--color-canvas);
  box-shadow: var(--shadow-canvas);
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

.launchpad-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(14rem, 1fr));
  gap: var(--grid-gutter);
}
.launchpad-card {
  display: flex;
  flex-direction: column;
  gap: 0.35rem;
  padding: var(--space-4) var(--space-5);
  border-radius: var(--radius-md);
  background: var(--color-sheen);
  transition: transform 0.18s ease, background-color 0.18s ease;
}
.launchpad-card:hover {
  transform: translateY(-2px);
  background: var(--color-surface-soft);
}
.launchpad-card__head {
  display: flex;
  justify-content: space-between;
  align-items: baseline;
  gap: 0.5rem;
}
.launchpad-card__cat {
  font-size: 0.7rem;
  color: var(--color-text-dim);
}
.launchpad-card__desc {
  margin: 0;
  font-size: var(--text-xs);
  color: var(--color-text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

@media (max-width: 48rem) {
  .hero {
    min-height: 72vh;
  }

  .latest {
    padding: 0 var(--space-2);
  }

  .latest__inner {
    padding: var(--space-5) var(--space-4) var(--space-6);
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
</style>
