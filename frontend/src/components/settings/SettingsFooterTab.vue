<script setup lang="ts">
import FileUploader from '../FileUploader.vue'

defineProps<{
  form: { footer_text: string }
  socialLinks: { name: string; url: string }[]
  icp: { enabled: boolean; number: string; link: string }
  police: { enabled: boolean; number: string; link: string; icon: string }
  iconUploading: boolean
  iconError: boolean
}>()

const emit = defineEmits<{
  mark: [field: string]
  uploadPoliceIcon: [files: File[]]
  policeIconInput: []
  policeIconError: []
  addSocial: []
  removeSocial: [index: number]
  socialChange: []
}>()
</script>

<template>
  <div class="st-stack">
    <section class="st-card">
      <div class="st-card__head">
        <div class="st-card__head-info">
          <h2 class="st-card__title">页脚内容</h2>
          <p class="st-card__desc">所有页面共用文案与社交链接。</p>
        </div>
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

      <div class="links-head">
        <div>
          <h3 class="st-label">社交链接 · {{ socialLinks.length }} / 10</h3>
          <p class="st-hint">支持 http://、https:// 和 mailto: 链接。</p>
        </div>
        <button
          class="button button--sm"
          type="button"
          :disabled="socialLinks.length >= 10"
          @click="emit('addSocial')"
        >
          + 添加链接
        </button>
      </div>
      <div v-if="socialLinks.length" class="social-list">
        <div v-for="(link, index) in socialLinks" :key="index" class="social-row">
          <input
            v-model="link.name"
            :aria-label="`链接 ${index + 1} 名称`"
            class="field__input social-row__name"
            type="text"
            maxlength="32"
            placeholder="名称，如 GitHub"
            @input="emit('socialChange')"
          />
          <input
            v-model="link.url"
            :aria-label="`链接 ${index + 1} 地址`"
            class="field__input"
            type="text"
            maxlength="255"
            placeholder="https://… 或 mailto:…"
            @input="emit('socialChange')"
          />
          <button
            class="button button--sm social-row__del"
            :aria-label="`移除链接 ${index + 1}`"
            type="button"
            @click="emit('removeSocial', index)"
          >
            移除
          </button>
        </div>
      </div>
      <p v-else class="empty-box">尚未添加社交链接。</p>
    </section>

    <div class="st-grid-2">
      <!-- ICP 备案 -->
      <section class="st-card">
        <div class="st-card__head">
          <div class="st-card__head-info">
            <h2 class="st-card__title">ICP 备案</h2>
            <p class="st-card__desc">仅展示在全局页脚，关闭时保留已填写内容。</p>
          </div>
          <label class="st-switch">
            <input
              v-model="icp.enabled"
              class="st-switch__input"
              type="checkbox"
              aria-label="显示 ICP 备案号"
              @change="emit('mark', 'icp')"
            />
            <span class="st-switch__track"><span class="st-switch__thumb" /></span>
          </label>
        </div>

        <div class="beian-body" :class="{ 'is-dimmed': !icp.enabled }">
          <label class="st-field">
            <span class="st-label">备案号</span>
            <input
              v-model="icp.number"
              class="field__input"
              type="text"
              placeholder="京ICP备00000000号"
              @input="emit('mark', 'icp')"
            />
          </label>
          <label class="st-field">
            <span class="st-label">查询链接</span>
            <input
              v-model="icp.link"
              class="field__input"
              type="text"
              placeholder="https://beian.miit.gov.cn/"
              @input="emit('mark', 'icp')"
            />
            <span class="st-hint">留空则默认跳转工信部备案系统首页。</span>
          </label>
        </div>
      </section>

      <!-- 公安备案 -->
      <section class="st-card">
        <div class="st-card__head">
          <div class="st-card__head-info">
            <h2 class="st-card__title">公安备案</h2>
            <p class="st-card__desc">与 ICP 备案独立开关，支持上传官方 PNG / SVG 图标。</p>
          </div>
          <label class="st-switch">
            <input
              v-model="police.enabled"
              class="st-switch__input"
              type="checkbox"
              aria-label="显示公安备案"
              @change="emit('mark', 'police')"
            />
            <span class="st-switch__track"><span class="st-switch__thumb" /></span>
          </label>
        </div>

        <div class="beian-body" :class="{ 'is-dimmed': !police.enabled }">
          <label class="st-field">
            <span class="st-label">备案号</span>
            <input
              v-model="police.number"
              class="field__input"
              type="text"
              placeholder="京公网安备00000000号"
              @input="emit('mark', 'police')"
            />
          </label>
          <label class="st-field">
            <span class="st-label">查询链接</span>
            <input
              v-model="police.link"
              class="field__input"
              type="text"
              placeholder="https://beian.mps.gov.cn/#/query/webSearch?code=…"
              @input="emit('mark', 'police')"
            />
          </label>
          <div class="st-field">
            <span class="st-label">备案图标</span>
            <div class="st-icon-row">
              <span class="st-icon-preview">
                <img
                  v-if="police.icon"
                  :src="police.icon"
                  alt="备案图标预览"
                  @error="emit('policeIconError')"
                />
                <span v-else>无</span>
              </span>
              <input
                v-model="police.icon"
                class="field__input st-icon-input"
                type="text"
                placeholder="留空则不显示图标"
                @input="emit('policeIconInput')"
              />
              <FileUploader
                accept="image/png,image/gif,image/webp,image/svg+xml"
                :disabled="iconUploading"
                :label="iconUploading ? '上传中…' : '上传图标'"
                compact
                @select="emit('uploadPoliceIcon', $event)"
              />
            </div>
            <p v-if="iconError" class="st-hint st-hint--error">
              图片加载失败，请检查地址是否可公开访问。
            </p>
            <details class="hint-details">
              <summary>图标填写说明</summary>
              <p class="st-hint">
                支持以 <code>http</code> 开头的公开图片 URL 或上传后的 <code>/uploads/…</code> 路径。建议 32×32 或 64×64 透明底 PNG / SVG（原样保存不转 WebP）。
              </p>
            </details>
          </div>
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped src="./settings-shared.css"></style>
<style scoped>
.beian-body {
  display: flex;
  flex-direction: column;
  gap: 0.9rem;
  transition: opacity 0.2s ease;
}

.beian-body.is-dimmed {
  opacity: 0.48;
}

.hint-details {
  font-size: 0.75rem;
  color: var(--color-text-dim);
}

.hint-details summary {
  cursor: pointer;
  color: var(--color-text-muted);
  user-select: none;
}

.hint-details p {
  margin-top: 0.35rem;
}

.links-head {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  align-items: center;
  gap: .6rem 1rem;
}
.links-head h3 { margin: 0 0 .35rem; }
.social-list {
  display: flex;
  flex-direction: column;
  gap: 0.6rem;
}

.social-row {
  display: grid;
  grid-template-columns: minmax(7rem, 11rem) minmax(0, 1fr) auto;
  align-items: center;
  gap: 0.55rem;
}

.social-row__del {
  color: var(--color-danger);
}

@media (max-width: 40rem) {
  .social-row {
    grid-template-columns: minmax(0, 1fr) auto;
  }
  .social-row__name {
    grid-column: 1 / -1;
  }
}
</style>
