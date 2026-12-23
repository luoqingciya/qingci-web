<script setup lang="ts">
import type { SiteTheme } from '../../api/types'
import { DEFAULT_ACCENT, DEFAULT_ACCENT_SECONDARY } from '../../utils/theme'
import FileUploader from '../FileUploader.vue'

defineProps<{
  theme: SiteTheme
  uploading: boolean
  accentPreview: string
  presets: { label: string; accent: string; secondary: string }[]
}>()

const emit = defineEmits<{
  themeChange: []
  uploadBg: [files: File[]]
  clearBg: []
  pickPreset: [item: { accent: string; secondary: string }]
  accentPicked: [event: Event, key: 'accent' | 'accent_secondary']
}>()
</script>

<template>
  <div class="st-grid-2">
    <!-- 左列：全局背景与层次 -->
    <section class="st-card">
      <div class="st-card__head">
        <div class="st-card__head-info">
          <h2 class="st-card__title">全局背景与层次</h2>
          <p class="st-card__desc">模糊度、遮罩与背景图修改会<strong>即时预览</strong>到当前页面。</p>
        </div>
      </div>

      <div class="bg-stage">
        <div
          class="bg-stage__img"
          :style="{
            backgroundImage: theme.background_image ? `url('${theme.background_image}')` : 'none',
            filter: `blur(${Math.min(theme.background_blur, 14)}px)`,
          }"
        />
        <div
          class="bg-stage__dim"
          :style="{ opacity: theme.background_image ? theme.background_dim / 100 : 0 }"
        />
        <div class="bg-stage__content">
          <span v-if="!theme.background_image" class="bg-stage__empty">当前未设置背景图（使用默认夜空底色）</span>
          <span v-else class="bg-stage__sample">清辞 · 文字可读性预览</span>
        </div>
      </div>

      <div class="bg-actions">
        <FileUploader
          accept="image/*"
          :disabled="uploading"
          :label="uploading ? '上传中…' : '上传背景图'"
          hint="JPG / PNG / WebP，长边 ≤ 2560"
          compact
          @select="emit('uploadBg', $event)"
        />
        <button
          v-if="theme.background_image"
          class="button button--sm"
          type="button"
          @click="emit('clearBg')"
        >
          清除背景图
        </button>
      </div>

      <label class="st-field">
        <div class="st-label-row">
          <span class="st-label">背景模糊度</span>
          <span class="st-val-pill">{{ theme.background_blur }} px</span>
        </div>
        <input
          v-model.number="theme.background_blur"
          class="st-range"
          type="range"
          :style="{ '--filled': theme.background_blur * 2.5 + '%' }"
          :aria-valuetext="theme.background_blur + ' 像素'"
          min="0"
          max="40"
          @input="emit('themeChange')"
        />
      </label>

      <label class="st-field">
        <div class="st-label-row">
          <span class="st-label">遮罩浓度（越高文字越清晰）</span>
          <span class="st-val-pill">{{ theme.background_dim }}%</span>
        </div>
        <input
          v-model.number="theme.background_dim"
          class="st-range"
          type="range"
          :style="{ '--filled': theme.background_dim + '%' }"
          :aria-valuetext="theme.background_dim + '%'"
          min="0"
          max="100"
          @input="emit('themeChange')"
        />
      </label>

      <div class="switch-row">
        <div class="switch-row__text">
          <span class="st-label">背景图固定不随滚动</span>
          <p class="st-hint">关闭后背景将随页面正文一起滚动。</p>
        </div>
        <label class="st-switch">
          <input
            v-model="theme.background_fixed"
            aria-label="固定背景图"
            class="st-switch__input"
            type="checkbox"
            @change="emit('themeChange')"
          />
          <span class="st-switch__track"><span class="st-switch__thumb" /></span>
        </label>
      </div>
    </section>

    <!-- 右列：主色调与实时预览 -->
    <section class="st-card">
      <div class="st-card__head">
        <div class="st-card__head-info">
          <h2 class="st-card__title">主色调与主题预览</h2>
          <p class="st-card__desc">支持一键预设或自定义十六进制色值，全站按钮、高亮与图表自动联动。</p>
        </div>
      </div>

      <div class="st-field">
        <span class="st-label">精选配色预设</span>
        <div class="presets">
          <button
            v-for="item in presets"
            :key="item.label"
            class="preset"
            type="button"
            :class="{ 'is-active': theme.accent === item.accent }"
            @click="emit('pickPreset', item)"
          >
            <span
              class="preset__swatch"
              :style="{ background: `linear-gradient(120deg, ${item.accent}, ${item.secondary})` }"
            />
            <span>{{ item.label }}</span>
          </button>
        </div>
      </div>

      <div class="color-pair">
        <label class="st-field">
          <span class="st-label">主色（Accent）</span>
          <div class="color-input-box">
            <input
              :value="theme.accent ?? DEFAULT_ACCENT"
              class="color-picker"
              type="color"
              aria-label="选择主色"
              @input="emit('accentPicked', $event, 'accent')"
            />
            <input
              v-model="theme.accent"
              class="field__input color-hex"
              type="text"
              placeholder="留空用默认"
              @input="emit('themeChange')"
            />
          </div>
        </label>

        <label class="st-field">
          <span class="st-label">副色（Secondary）</span>
          <div class="color-input-box">
            <input
              :value="theme.accent_secondary ?? DEFAULT_ACCENT_SECONDARY"
              class="color-picker"
              type="color"
              aria-label="选择副色"
              @input="emit('accentPicked', $event, 'accent_secondary')"
            />
            <input
              v-model="theme.accent_secondary"
              class="field__input color-hex"
              type="text"
              placeholder="留空用默认"
              @input="emit('themeChange')"
            />
          </div>
        </label>
      </div>

      <div class="theme-preview-card">
        <div class="theme-preview-bar" :style="{ background: accentPreview }">
          主色渐变效果预览
        </div>
        <div class="theme-preview-row">
          <span class="preview-btn" :style="{ background: accentPreview }">主要按钮</span>
          <span class="preview-chip">激活标签</span>
          <span class="preview-link">文字链接 →</span>
        </div>
      </div>
    </section>
  </div>
</template>

<style scoped src="./settings-shared.css"></style>
<style scoped>
.bg-stage {
  position: relative;
  display: flex;
  align-items: center;
  justify-content: center;
  width: 100%;
  aspect-ratio: 16 / 9;
  max-height: 13.5rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-md);
  background: radial-gradient(ellipse at 40% 35%, var(--color-accent-soft), var(--color-bg) 72%);
  overflow: hidden;
}

.bg-stage__img {
  position: absolute;
  inset: -10%;
  background-size: cover;
  background-position: center;
}

.bg-stage__dim {
  position: absolute;
  inset: 0;
  background: #000;
  pointer-events: none;
}

.bg-stage__content {
  position: relative;
  z-index: 1;
  padding: 0.5rem 1rem;
  text-align: center;
}

.bg-stage__empty {
  font-size: 0.78rem;
  color: var(--color-text-muted);
}

.bg-stage__sample {
  font-size: 1rem;
  font-weight: 600;
  letter-spacing: 0.04em;
  color: var(--color-text);
  text-shadow: 0 2px 12px rgba(0, 0, 0, 0.55);
}

.bg-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.65rem;
}

.switch-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 1rem;
  padding-top: 0.75rem;
  border-top: 1px solid var(--color-hairline);
}

.switch-row__text {
  display: flex;
  flex-direction: column;
  gap: 0.15rem;
}

.presets {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 0.6rem;
}

.preset {
  display: flex;
  align-items: center;
  gap: 0.55rem;
  padding: 0.55rem 0.75rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-sm);
  background: var(--color-input);
  font-size: 0.8rem;
  color: var(--color-text-muted);
  cursor: pointer;
  transition: border-color 0.18s ease, background-color 0.18s ease, color 0.18s ease;
}

.preset:hover {
  border-color: var(--color-border-strong);
  color: var(--color-text);
}

.preset.is-active {
  border-color: var(--color-accent-border);
  background: var(--color-accent-soft);
  color: var(--color-text);
}

.preset__swatch {
  flex-shrink: 0;
  width: 1.05rem;
  height: 1.05rem;
  border-radius: 50%;
  box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.25);
}

.color-pair {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 0.75rem;
}

.color-input-box {
  display: flex;
  align-items: center;
  gap: 0.5rem;
}

.color-picker {
  flex-shrink: 0;
  width: 2.5rem;
  height: 2.35rem;
  padding: 0.15rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-input);
  cursor: pointer;
}

.color-hex {
  flex: 1;
  min-width: 0;
  font-family: var(--font-mono);
}

.theme-preview-card {
  display: flex;
  flex-direction: column;
  gap: 0.85rem;
  margin-top: auto;
  padding: 0.95rem 1rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-md);
  background: var(--color-input);
}

.theme-preview-bar {
  padding: 0.5rem;
  border-radius: var(--radius-sm);
  font-size: 0.76rem;
  font-weight: 600;
  color: var(--color-on-accent);
  text-align: center;
}

.theme-preview-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.65rem;
  font-size: 0.78rem;
}

.preview-btn {
  padding: 0.34rem 0.85rem;
  border-radius: var(--radius-sm);
  font-weight: 600;
  color: var(--color-on-accent);
}

.preview-chip {
  padding: 0.25rem 0.65rem;
  border: 1px solid var(--color-accent-border);
  border-radius: var(--radius-pill);
  background: var(--color-accent-soft);
  color: var(--color-accent);
}

.preview-link {
  color: var(--color-accent);
  font-weight: 500;
}

@media (max-width: 40rem) {
  .presets,
  .color-pair {
    grid-template-columns: 1fr;
  }
}
</style>
