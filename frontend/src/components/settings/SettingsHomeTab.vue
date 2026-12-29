<script setup lang="ts">
import { computed } from 'vue'
import type { PlatformModules } from '../../api/platform'
import { moduleLabels } from './moduleLabels'
import { Clock3, Quote, Shuffle } from '@lucide/vue'
import type { HomeWidget } from '../../api/types'
import { WIDGET_LABELS, WIDGETS } from '../../utils/homeWidgets'
import FileUploader from '../FileUploader.vue'

const options = {
  clock: { icon: Clock3, hint: '显示访客当地的时间和日期' },
  quote: { icon: Quote, hint: '每天一句短句，访客可手动换一句' },
  random: { icon: Shuffle, hint: '从已发布文章中随机打开一篇' },
}

const props = defineProps<{
  widgets: HomeWidget[]
  modules: PlatformModules
  heroImages: string[]
  heroUploading: boolean
}>()

const homeMode = computed(() => props.modules.enable_portal ? props.modules.home_mode : 'classic')

const emit = defineEmits<{
  openModules: []
  updateWidgets: [keys: HomeWidget[]]
  updateHomeMode: [mode: 'classic' | 'portal']
  uploadHero: [files: File[]]
  moveHero: [index: number, delta: number]
  removeHero: [index: number]
}>()

function toggleWidget(key: HomeWidget) {
  const selected = new Set(props.widgets)
  if (selected.has(key)) selected.delete(key)
  else selected.add(key)
  emit('updateWidgets', WIDGETS.filter(item => selected.has(item)))
}
</script>

<template>
  <div class="st-stack">
    <p v-if="!modules.enable_portal || !modules.enable_blog" class="st-hint">
      <template v-if="!modules.enable_portal">{{ moduleLabels.enable_portal }}已关闭，首页暂用经典模式。</template>
      <template v-if="!modules.enable_blog">{{ moduleLabels.enable_blog }}已关闭，随机文章挂件暂时隐藏。</template>
      <button type="button" class="button button--sm" @click="emit('openModules')">管理模块</button>
    </p>
    <section class="st-card">
      <div class="st-card__head">
        <div class="st-card__head-info">
          <h2 class="st-card__title">主站首页形态</h2>
          <p class="st-card__desc">选择访客打开主站根路径时看到的内容布局（随全局保存按钮生效）。</p>
        </div>
      </div>

      <div class="st-grid-2">
        <button
          class="mode-card"
          :class="{ 'is-active': homeMode === 'classic' }"
          type="button"
          :aria-pressed="homeMode === 'classic'"
          @click="emit('updateHomeMode', 'classic')"
        >
          <div class="mode-wireframe" aria-hidden="true">
            <div class="mw-hero" />
            <div class="mw-row">
              <div class="mw-bar" />
              <div class="mw-bar" />
            </div>
          </div>
          <div class="mode-meta">
            <div class="mode-title">
              <strong>经典博客模式</strong>
              <span v-if="homeMode === 'classic'" class="mode-badge">当前</span>
            </div>
            <p class="st-hint">Hero 品牌展示 + 最近文章列表，适合以阅读与写作为主。</p>
          </div>
        </button>

        <button
          class="mode-card"
          :class="{ 'is-active': homeMode === 'portal' }"
          type="button"
          :aria-pressed="homeMode === 'portal'"
          :disabled="!modules.enable_portal"
          @click="emit('updateHomeMode', 'portal')"
        >
          <div class="mode-wireframe" aria-hidden="true">
            <div class="mw-hero mw-hero--short" />
            <div class="mw-grid">
              <div class="mw-cell" />
              <div class="mw-cell" />
              <div class="mw-cell" />
            </div>
            <div class="mw-row">
              <div class="mw-bar" />
            </div>
          </div>
          <div class="mode-meta">
            <div class="mode-title">
              <strong>平台门户模式</strong>
              <span v-if="homeMode === 'portal'" class="mode-badge">当前</span>
            </div>
            <p class="st-hint">Hero + 个人服务导航卡片 + 最近文章，一站式直达各 Web 服务。</p>
          </div>
        </button>
      </div>
    </section>

    <section class="st-card" aria-labelledby="widgets-label">
      <div class="st-card__head">
        <div class="st-card__head-info">
          <h2 id="widgets-label" class="st-card__title">首页挂件</h2>
          <p class="st-card__desc">显示在首页按钮下方，访客可自行收起。没有公开文章时，随机文章入口会自动隐藏。</p>
        </div>
        <span class="st-card__badge">{{ widgets.length }} / {{ WIDGETS.length }}</span>
      </div>
      <div class="widget-list">
        <label v-for="key in WIDGETS" :key="key" class="st-switch widget-choice">
          <component :is="options[key].icon" :size="19" aria-hidden="true" />
          <span class="widget-label">
            <span class="st-label">{{ WIDGET_LABELS[key] }}</span>
            <span class="st-hint">{{ options[key].hint }}</span>
          </span>
          <input type="checkbox" class="st-switch__input" :aria-label="WIDGET_LABELS[key]"
            :disabled="key === 'random' && !modules.enable_blog" :checked="widgets.includes(key)" @change="toggleWidget(key)" />
          <span class="st-switch__track"><span class="st-switch__thumb" /></span>
        </label>
      </div>
    </section>

    <!-- 首页轮播图 -->
    <section class="st-card">
      <div class="st-card__head">
        <div class="st-card__head-info">
          <h2 class="st-card__title">首页轮播图</h2>
          <p class="st-card__desc">按顺序播放，支持上/下位调整与移除，留空时显示全局背景或默认夜景。</p>
        </div>
        <span class="st-card__badge">{{ heroImages.length }} / 10</span>
      </div>

      <div v-if="heroImages.length" class="hero-grid">
        <div v-for="(url, index) in heroImages" :key="url" class="hero-card">
          <div class="hero-card__media">
            <img :src="url" alt="" loading="lazy" />
            <span class="hero-card__idx">#{{ index + 1 }}</span>
          </div>
          <div class="hero-card__ops">
            <button
              class="op-btn"
              type="button"
              :disabled="index === 0"
              @click="emit('moveHero', index, -1)"
            >
              ← 左移
            </button>
            <button
              class="op-btn"
              type="button"
              :disabled="index === heroImages.length - 1"
              @click="emit('moveHero', index, 1)"
            >
              右移 →
            </button>
            <button class="op-btn op-btn--danger" type="button" @click="emit('removeHero', index)">
              移除
            </button>
          </div>
        </div>
      </div>
      <p v-else class="empty-box">还没有上传轮播图。</p>

      <div>
        <FileUploader
          accept="image/*"
          :disabled="heroUploading || heroImages.length >= 10"
          :label="heroUploading ? '上传中…' : '上传轮播图'"
          hint="建议 16:9 横图，单张不超过 5MB"
          compact
          @select="emit('uploadHero', $event)"
        />
      </div>
    </section>
  </div>
</template>

<style scoped src="./settings-shared.css"></style>
<style scoped>
.mode-card:disabled { opacity: 0.58; cursor: not-allowed; }
.widget-list {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 16rem), 1fr));
  gap: 1rem 1.8rem;
}
.widget-choice { gap: .8rem; min-height: 3rem; }
.widget-choice > svg { color: var(--color-accent); flex: none; }
.widget-label { display: grid; flex: 1; gap: .2rem; }
.widget-choice .st-switch__track { flex: none; }

.mode-card {
  display: flex;
  flex-direction: column;
  gap: 0.85rem;
  padding: 1rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-md);
  background: var(--color-input);
  text-align: left;
  cursor: pointer;
  transition: border-color 0.18s ease, background-color 0.18s ease, transform 0.18s ease;
}

.mode-card:hover {
  border-color: var(--color-border-strong);
  transform: translateY(-1px);
}

.mode-card.is-active {
  border-color: var(--color-accent-border);
  background: var(--color-accent-soft);
}

.mode-wireframe {
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
  padding: 0.65rem;
  border-radius: var(--radius-sm);
  background: var(--color-bg);
  border: 1px solid var(--color-hairline);
}

.mw-hero {
  height: 2.3rem;
  border-radius: 4px;
  background: linear-gradient(120deg, var(--color-accent-soft), rgba(255, 255, 255, 0.05));
}

.mw-hero--short {
  height: 1.5rem;
}

.mw-grid {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 0.35rem;
}

.mw-cell {
  height: 1.05rem;
  border-radius: 3px;
  background: var(--color-accent-soft);
  border: 1px solid var(--color-accent-border);
}

.mw-row {
  display: flex;
  gap: 0.35rem;
}

.mw-bar {
  flex: 1;
  height: 0.6rem;
  border-radius: 3px;
  background: var(--color-surface-strong);
}

.mode-meta {
  display: flex;
  flex-direction: column;
  gap: 0.25rem;
}

.mode-title {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  color: var(--color-text);
  font-size: 0.9rem;
}

.mode-badge {
  padding: 0.1rem 0.48rem;
  border-radius: var(--radius-pill);
  background: var(--color-accent);
  color: var(--color-on-accent);
  font-size: 0.68rem;
  font-weight: 600;
}

.hero-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(12.5rem, 1fr));
  gap: 0.85rem;
}

.hero-card {
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-md);
  background: var(--color-input);
  overflow: hidden;
}

.hero-card__media {
  position: relative;
}

.hero-card__media img {
  display: block;
  width: 100%;
  aspect-ratio: 16 / 9;
  object-fit: cover;
}

.hero-card__idx {
  position: absolute;
  top: 0.4rem;
  left: 0.4rem;
  padding: 0.12rem 0.42rem;
  border-radius: var(--radius-xs);
  background: rgba(7, 8, 16, 0.78);
  color: var(--color-accent);
  font-family: var(--font-mono);
  font-size: 0.68rem;
}

.hero-card__ops {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.35rem;
  padding: 0.4rem 0.55rem;
  border-top: 1px solid var(--color-hairline);
}

.op-btn {
  padding: 0.18rem 0.38rem;
  border: none;
  border-radius: var(--radius-xs);
  background: transparent;
  color: var(--color-text-secondary);
  font-size: 0.72rem;
  cursor: pointer;
}

.op-btn:hover:not(:disabled) {
  background: var(--color-hover);
  color: var(--color-text);
}

.op-btn:disabled {
  opacity: 0.35;
  cursor: not-allowed;
}

.op-btn--danger {
  color: var(--color-danger);
}
</style>
