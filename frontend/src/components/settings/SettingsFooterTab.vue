<script setup lang="ts">
import { computed } from 'vue'
import { DEFAULT_ICP_LINK } from '../../utils/registration'
import SettingsIconField from './SettingsIconField.vue'

const props = defineProps<{
  form: { footer_text: string }
  socialLinks: { name: string; url: string }[]
  icp: { enabled: boolean; number: string; link: string }
  police: { enabled: boolean; number: string; link: string; icon: string }
  iconUploading: boolean
}>()

const records = computed(() => [
  { key: 'icp', title: 'ICP 备案', data: props.icp, example: '京ICP备00000000号', url: DEFAULT_ICP_LINK },
  { key: 'police', title: '公安备案', data: props.police, example: '京公网安备00000000号', url: 'https://beian.mps.gov.cn/#/query/webSearch?code=…' },
])

const emit = defineEmits<{
  uploadPoliceIcon: [files: File[]]
  addSocial: []
  removeSocial: [index: number]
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
          />
          <input
            v-model="link.url"
            :aria-label="`链接 ${index + 1} 地址`"
            class="field__input"
            type="text"
            maxlength="255"
            placeholder="https://… 或 mailto:…"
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
      <section v-for="record in records" :key="record.key" class="st-card">
        <div class="st-card__head">
          <div class="st-card__head-info">
            <h2 class="st-card__title">{{ record.title }}</h2>
            <p v-if="!record.data.enabled" class="st-card__desc">已隐藏，保留原有配置。</p>
          </div>
          <label class="st-switch">
            <input v-model="record.data.enabled" class="st-switch__input" type="checkbox" :aria-label="'显示' + record.title" />
            <span class="st-switch__track"><span class="st-switch__thumb" /></span>
          </label>
        </div>
        <div v-if="record.data.enabled" class="beian-body">
          <label class="st-field">
            <span class="st-label">备案号</span>
            <input v-model="record.data.number" class="field__input" type="text" :placeholder="record.example" />
          </label>
          <details class="hint-details">
            <summary>{{ record.key === 'icp' ? '查询链接' : '查询链接与图标' }}</summary>
            <label class="st-field">
              <span class="st-label">查询链接</span>
              <input v-model="record.data.link" class="field__input" type="url" :placeholder="record.url" />
              <span v-if="record.key === 'icp'" class="st-hint">留空使用工信部备案系统首页。</span>
            </label>
            <SettingsIconField v-if="record.key === 'police'" v-model="police.icon" label="备案图标"
              accept="image/png,image/gif,image/webp,image/svg+xml" :uploading="iconUploading"
              @upload="emit('uploadPoliceIcon', $event)">
              支持公开图片地址或上传图标，建议使用 32 × 32 或 64 × 64 的透明 PNG 或 SVG。
            </SettingsIconField>
          </details>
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
}

.hint-details > .st-field {
  margin-top: 0.85rem;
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
