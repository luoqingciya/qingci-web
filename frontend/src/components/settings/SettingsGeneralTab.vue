<script setup lang="ts">
import { computed, ref } from 'vue'
import { Eye, PenLine, BookOpen } from '@lucide/vue'
import AdminHorizon from '../AdminHorizon.vue'
import { renderMarkdown } from '../../composables/useMarkdown'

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

const preview = ref(false)
const aboutHtml = computed(() => renderMarkdown(props.form.about_content))
const aboutLength = computed(() => props.form.about_content.length)
</script>

<template>
  <div class="st-stack">
    <section class="st-card identity">
      <div class="brand-fields">
        <div class="st-card__head">
          <div class="st-card__head-info">
            <h2 class="st-card__title">站点标识</h2>
            <p class="st-card__desc">设置访客看到的站点名称、签名和图标。</p>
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
              <img :src="form.favicon || '/favicon.svg'" alt="站点图标预览" />
            </span>
            <input
              v-model="form.favicon"
              class="field__input st-icon-input" aria-label="站点图标地址"
              type="text"
              placeholder="图标地址，留空使用默认图标"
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
            支持 PNG、SVG 或 ICO，建议尺寸 32 × 32 或 64 × 64。
          </p>
        </div>
      </div>
      <aside class="brand-preview" aria-label="品牌预览">
        <span class="preview-label"><Eye :size="15" aria-hidden="true"/> 品牌预览</span>
        <AdminHorizon />
        <div class="brand-copy">
          <strong>{{ form.site_name || '站点名称' }}</strong>
          <p v-if="form.tagline">{{ form.tagline }}</p>
        </div>
        <small>{{ form.footer_text }}</small>
      </aside>
    </section>

    <section class="st-card about">
      <div class="st-card__head">
        <div class="st-card__head-info">
          <h2 class="st-card__title"><BookOpen :size="18" aria-hidden="true" /> 关于页</h2>
          <p class="st-card__desc">使用 Markdown 编辑主站的「关于」页面。</p>
        </div>
        <button class="button button--sm" type="button" :aria-pressed="preview" @click="preview = !preview">
          <PenLine v-if="preview" :size="15" aria-hidden="true" /><Eye v-else :size="15" aria-hidden="true" />
          {{ preview ? '继续编辑' : '预览' }}
        </button>
      </div>

      <div v-if="preview" class="about-preview">
        <div v-if="form.about_content.trim()" class="markdown" v-html="aboutHtml" />
        <p v-else class="st-hint">输入内容后即可查看排版。</p>
      </div>
      <label v-show="!preview" class="st-field">
        <textarea aria-label="关于页内容"
          v-model="form.about_content"
          class="field__textarea about-editor"
          rows="10"
          placeholder="# 关于我&#10;&#10;写点介绍、技术栈或联系方式…"
          @input="emit('mark', 'about_content')"
        />
      </label>
      <span class="st-hint counter">{{ aboutLength }} 字符</span>
    </section>
  </div>
</template>

<style scoped src="./settings-shared.css"></style>
<style scoped>
.st-stack { container-type:inline-size; }
.st-card.identity {
  display:grid; grid-template-columns:minmax(0,1.65fr) minmax(0,1fr);
  padding:0; gap:0; overflow:hidden;
}
.brand-fields { display:flex; flex-direction:column; gap:1.05rem; padding:clamp(1rem,2vw,1.55rem); min-width:0; }
.identity .st-card__head,.about .st-card__head { padding:0; border:0; }
.brand-preview {
  position:relative; isolation:isolate; display:flex; flex-direction:column;
  align-items:center; justify-content:center; overflow:hidden;
  background:radial-gradient(ellipse at 50% 22%, #34313a, #181c29 45%, #10131d 100%);
  border-left:1px solid var(--color-border-soft); padding:3.5rem 1.3rem 1.4rem;
  text-align:center; min-height:20rem; gap:1.5rem;
}
.preview-label { position:absolute; top:1.15rem; right:1.25rem; display:flex; align-items:center; gap:.4rem; font-size:var(--text-xs); color:var(--color-text-muted); }
.brand-preview .horizon { width:160%; flex:none; margin:0 0 -.6rem -46%; mask-image:linear-gradient(to bottom,transparent,#000 18%,#000 82%,transparent); }
.brand-copy { max-width:100%; overflow-wrap:anywhere; }
.brand-copy strong { font-size:clamp(1.4rem,2vw,2rem); font-family:var(--font-serif,serif); letter-spacing:.04em; color:#f8e8c6; }
.brand-copy p { font-size:var(--text-sm); margin:.5rem 0 0; line-height:1.7; color:#d1d1dd; }
.brand-preview small { font-size:var(--text-xs); color:#b3b6c6; overflow-wrap:anywhere; max-width:100%; }
.about .st-card__title { display:flex; gap:.45rem; align-items:center; }
.about .st-card__title svg { color:var(--color-accent); }
.about-preview { min-height:14rem; padding:1rem; overflow-wrap:anywhere; }
.counter { text-align:right; font-variant-numeric:tabular-nums; }
@container(max-width:54rem) {
  .st-card.identity { grid-template-columns:minmax(0,1fr); }
  .brand-preview { border:0; border-top:1px solid var(--color-border-soft); min-height:11rem; align-items:flex-start; text-align:left; padding:3.2rem 1rem 1rem; gap:1rem; }
  .preview-label { left:1rem; top:1rem; }
  .brand-preview .horizon { position:absolute; z-index:-1; width:80%; right:-10%; top:10%; mask-image:linear-gradient(90deg,transparent,#000 65%); }
  .brand-copy,.brand-preview small { max-width:64%; }
}
@container(max-width:32rem) {
  .brand-fields .st-grid-2 { grid-template-columns:minmax(0,1fr); }
  .brand-preview .horizon { width:125%; right:-27%; top:15%; }
  .about .st-card__head { flex-wrap:wrap; gap:.5rem; }
}
.about-editor {
  font-family: var(--font-mono);
  font-size: 0.85rem;
  line-height: 1.65;
  min-height: 14rem;
}
</style>
