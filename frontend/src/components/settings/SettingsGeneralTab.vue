<script setup lang="ts">
import { computed } from 'vue'

import FileUploader from '../FileUploader.vue'

const props = defineProps<{
  form: {
    site_name: string
    tagline: string
    favicon: string
    footer_text: string
    about_content: string
  }
  faviconUploading: boolean
}>()

const emit = defineEmits<{
  mark: [field: string]
  uploadFavicon: [files: File[]]
  clearFavicon: []
}>()

const aboutLength = computed(() => props.form.about_content.length)
</script>

<template>
  <div class="st-stack">
    <section class="st-card">
      <div class="st-card__head">
        <div class="st-card__head-info">
          <h2 class="st-card__title">站点基础信息</h2>
          <p class="st-card__desc">用于主站标题栏、浏览器标签页图标及全局页脚品牌展示。</p>
        </div>
      </div>

      <div class="st-grid-2">
        <label class="st-field">
          <span class="st-label">站点名称</span>
          <input
            v-model="form.site_name"
            class="field__input"
            type="text"
            maxlength="64"
            placeholder="例如：清辞"
            @input="emit('mark', 'site_name')"
          />
        </label>

        <label class="st-field">
          <span class="st-label">签名 / 副标题</span>
          <input
            v-model="form.tagline"
            class="field__input"
            type="text"
            maxlength="255"
            placeholder="一句简短的个人简介或标语"
            @input="emit('mark', 'tagline')"
          />
        </label>
      </div>

      <label class="st-field">
        <span class="st-label">页脚文案</span>
        <input
          v-model="form.footer_text"
          class="field__input"
          type="text"
          maxlength="255"
          placeholder="例如：© 2026 清辞 · 个人 Web 服务平台"
          @input="emit('mark', 'footer_text')"
        />
      </label>

      <div class="st-field">
        <span class="st-label">站点图标（Favicon）</span>
        <div class="st-icon-row">
          <span class="st-icon-preview">
            <img v-if="form.favicon" :src="form.favicon" alt="站点图标预览" />
            <span v-else>无</span>
          </span>
          <input
            v-model="form.favicon"
            class="field__input st-icon-input" aria-label="站点图标地址"
            type="text"
            placeholder="留空则使用默认图标，或点击右侧上传"
            @input="emit('mark', 'favicon')"
          />
          <FileUploader
            accept="image/png,image/svg+xml,image/x-icon,.ico"
            :disabled="faviconUploading"
            :label="faviconUploading ? '上传中…' : '上传图标'"
            compact
            @select="emit('uploadFavicon', $event)"
          />
          <button
            v-if="form.favicon"
            class="button button--sm"
            type="button"
            @click="emit('clearFavicon')"
          >
            清除
          </button>
        </div>
        <p class="st-hint">
          建议使用正方形透明底 PNG / SVG / ICO（32×32 或 64×64），上传后自动填入 <code>/uploads/…</code>，保持原格式不转 WebP。
        </p>
      </div>
    </section>

    <section class="st-card">
      <div class="st-card__head">
        <div class="st-card__head-info">
          <h2 class="st-card__title">关于页内容（Markdown）</h2>
          <p class="st-card__desc">展示在主站 <code>/about</code> 页面，支持标准 Markdown 语法（自动经 XSS 消毒）。</p>
        </div>
        <span class="st-card__badge">{{ aboutLength }} 字符</span>
      </div>

      <label class="st-field">
        <textarea
          v-model="form.about_content"
          class="field__textarea about-editor"
          rows="10"
          placeholder="# 关于我&#10;&#10;写点介绍、技术栈或联系方式…"
          @input="emit('mark', 'about_content')"
        />
      </label>
    </section>
  </div>
</template>

<style scoped src="./settings-shared.css"></style>
<style scoped>
.about-editor {
  font-family: var(--font-mono);
  font-size: 0.85rem;
  line-height: 1.65;
  min-height: 14rem;
}
</style>
