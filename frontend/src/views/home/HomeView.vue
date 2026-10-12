<script setup lang="ts">
/**
 * 首页（规划书 7.1 / 7.2）：全屏大图轮播 + 站点名/签名 + 导航 + 页脚。
 */
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'

import SiteFooter from '../../components/SiteFooter.vue'
import { useSiteStore } from '../../stores/site'
import { areaUrl } from '../../utils/nav'

// 规划书 7.2：轮播间隔 5–8 秒，取 6 秒
const ROTATE_INTERVAL_MS = 6000

const site = useSiteStore()
const activeIndex = ref(0)

const heroImages = computed(() => site.config?.hero_images ?? [])
const siteName = computed(() => site.config?.site_name ?? 'qingci-web')
const tagline = computed(() => site.config?.tagline ?? '')
const blogUrl = areaUrl('blog')
const shareUrl = areaUrl('share')

let rotateTimer: number | undefined

function stopRotation(): void {
  if (rotateTimer !== undefined) {
    window.clearInterval(rotateTimer)
    rotateTimer = undefined
  }
}

function startRotation(): void {
  stopRotation()
  if (heroImages.value.length < 2) return
  rotateTimer = window.setInterval(() => {
    activeIndex.value = (activeIndex.value + 1) % heroImages.value.length
  }, ROTATE_INTERVAL_MS)
}

onMounted(async () => {
  await site.load()
  startRotation()
})

// 配置异步到达或图片数量变化时，重置轮播
watch(heroImages, () => {
  activeIndex.value = 0
  startRotation()
})

onUnmounted(stopRotation)
</script>

<template>
  <div class="home">
    <section class="hero">
      <!-- 背景：多张图交叉淡入；无图时用渐变兜底 -->
      <div
        v-for="(image, index) in heroImages"
        :key="image"
        class="hero__bg"
        :class="{ 'is-active': index === activeIndex }"
        :style="{ backgroundImage: `url(${image})` }"
      />
      <div v-if="!heroImages.length" class="hero__bg hero__bg--fallback is-active" />
      <div class="hero__overlay" />

      <div class="hero__content">
        <h1 class="hero__title">{{ siteName }}</h1>
        <p v-if="tagline" class="hero__tagline">{{ tagline }}</p>

        <nav class="hero__nav" aria-label="主导航">
          <a class="hero__button" :href="blogUrl">博客</a>
          <a class="hero__button" :href="shareUrl">分享</a>
          <RouterLink class="hero__button" to="/about">关于</RouterLink>
        </nav>

        <div v-if="heroImages.length > 1" class="hero__dots">
          <button
            v-for="(image, index) in heroImages"
            :key="image"
            class="hero__dot"
            :class="{ 'is-active': index === activeIndex }"
            type="button"
            :aria-label="`切换到第 ${index + 1} 张背景图`"
            @click="activeIndex = index"
          />
        </div>
      </div>

      <SiteFooter class="hero__footer" :config="site.config" />
    </section>
  </div>
</template>

<style scoped>
.home {
  min-height: 100vh;
}

.hero {
  position: relative;
  display: flex;
  flex-direction: column;
  justify-content: space-between;
  min-height: 100vh;
  overflow: hidden;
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

.hero__bg--fallback {
  background-image: linear-gradient(135deg, #1b2735 0%, #090a0f 100%);
}

.hero__overlay {
  position: absolute;
  inset: 0;
  background: var(--hero-overlay);
}

.hero__content {
  position: relative;
  z-index: 1;
  display: flex;
  flex: 1;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  padding: 4rem 1.25rem 2rem;
  text-align: center;
}

.hero__title {
  margin: 0;
  font-size: clamp(2.25rem, 6vw, 4rem);
  font-weight: 600;
  letter-spacing: 0.04em;
  color: #fff;
  text-shadow: 0 2px 24px rgba(0, 0, 0, 0.45);
}

.hero__tagline {
  margin: 1rem 0 0;
  font-size: clamp(0.95rem, 2vw, 1.125rem);
  color: rgba(255, 255, 255, 0.82);
  letter-spacing: 0.08em;
}

.hero__nav {
  display: flex;
  flex-wrap: wrap;
  gap: 0.875rem;
  justify-content: center;
  margin-top: 2.5rem;
}

.hero__button {
  min-width: 6.5rem;
  padding: 0.625rem 1.5rem;
  border: 1px solid rgba(255, 255, 255, 0.45);
  border-radius: 999px;
  font-size: 0.9375rem;
  color: #fff;
  background: rgba(255, 255, 255, 0.06);
  backdrop-filter: blur(6px);
  transition:
    background 0.25s ease,
    border-color 0.25s ease,
    transform 0.25s ease;
}

.hero__button:hover {
  border-color: rgba(255, 255, 255, 0.9);
  background: rgba(255, 255, 255, 0.18);
  transform: translateY(-2px);
}

.hero__dots {
  display: flex;
  gap: 0.5rem;
  margin-top: 2.5rem;
}

.hero__dot {
  width: 0.5rem;
  height: 0.5rem;
  padding: 0;
  border: none;
  border-radius: 50%;
  background: rgba(255, 255, 255, 0.4);
  cursor: pointer;
  transition:
    background 0.25s ease,
    transform 0.25s ease;
}

.hero__dot.is-active {
  background: #fff;
  transform: scale(1.25);
}

.hero__footer {
  position: relative;
  z-index: 1;
}
</style>
