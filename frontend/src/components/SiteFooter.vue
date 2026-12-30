<script setup lang="ts">
import { DEFAULT_ICP_LINK } from '../utils/registration'
import { version } from '../../package.json'
import LakeNight from './LakeNight.vue'
import { computed, defineAsyncComponent } from 'vue'
import { Share2 } from '@lucide/vue'
import { preview, sharing, selectedPreview } from '../composables/usePageMeta'
import { contactHref, portalHref } from '../utils/nav'

import type { SiteConfig } from '../api/types'
import { useSiteStore } from '../stores/site'

const site = useSiteStore()
const PageShareDialog = defineAsyncComponent(() => import('./PageShareDialog.vue'))

const props = defineProps<{ config: SiteConfig | null; landscape?: boolean }>()

const showIcp = computed(() => Boolean(props.config?.icp_enabled && props.config?.icp_number))
const showPolice = computed(() =>
  Boolean(props.config?.police_enabled && props.config?.police_number),
)
const socialLinks = computed(() => (props.config?.social_links ?? []).map(link => ({ ...link, href: contactHref(link.url) })))
const footerText = computed(() => props.config?.footer_text ?? '')

const icpHref = computed(() => portalHref(props.config?.icp_link ?? '') ?? DEFAULT_ICP_LINK)
/** 公安备案链接允许留空：留空时渲染成纯文本，不要给一个点了没反应的 `#`。 */
const policeHref = computed(() => portalHref(props.config?.police_link ?? ''))
</script>

<template>
  <LakeNight v-if="landscape && !site.backgroundReady" distant />
  <PageShareDialog v-if="preview && sharing" :page="selectedPreview || preview" @close="sharing = false" />
  <footer class="footer">
    <div class="footer__row">
      <button v-if="preview" class="footer__link" type="button" aria-haspopup="dialog" @click="sharing = true">
        <Share2 :size="15" aria-hidden="true" /> 分享此页
      </button>
      <a class="footer__link" :href="'https://github.com/luoqingciya/qingci-web/tree/v' + version"
        target="_blank" rel="noopener noreferrer" title="AGPLv3 · 查看此版本源代码">源代码</a>
      <span v-if="footerText" class="footer__text">{{ footerText }}</span>

      <a
        v-if="showIcp"
        class="footer__link"
        :href="icpHref"
        target="_blank"
        rel="noopener noreferrer"
      >
        {{ config?.icp_number }}
      </a>

      <a
        v-if="showPolice && policeHref"
        class="footer__link footer__link--police"
        :href="policeHref"
        target="_blank"
        rel="noopener noreferrer"
      >
        <img
          v-if="config?.police_icon"
          class="footer__icon"
          :src="config.police_icon"
          alt="公安备案图标"
        />
        <span>{{ config?.police_number }}</span>
      </a>
      <span v-else-if="showPolice" class="footer__link footer__link--police">
        <img
          v-if="config?.police_icon"
          class="footer__icon"
          :src="config.police_icon"
          alt="公安备案图标"
        />
        <span>{{ config?.police_number }}</span>
      </span>
    </div>

    <div v-if="socialLinks.length" class="footer__row">
      <template v-for="link in socialLinks" :key="link.url">
        <a
          v-if="link.href"
          class="footer__link"
          :href="link.href"
          target="_blank"
          rel="noopener noreferrer"
        >
          {{ link.name }}
        </a>
        <span v-else class="footer__text">{{ link.name }}</span>
      </template>
    </div>
  </footer>
</template>

<style scoped>
.footer {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: var(--space-2);
  width: 100%;
  max-width: var(--content-max);
  margin: 0 auto;
  padding: var(--space-6) var(--space-5) var(--space-8);
  border-top: 1px solid var(--color-border-soft);
  font-size: var(--text-sm);
  color: var(--color-text-muted);
  text-align: center;
  font-variant-numeric: tabular-nums;
}

.footer__row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: center;
  gap: 0.75rem 1.25rem;
}

.footer__text {
  opacity: 0.9;
}

.footer__link {
  display: inline-flex;
  align-items: center;
  gap: 0.375rem;
  opacity: 0.85;
  transition: opacity 0.2s ease;
}

button.footer__link {
  min-height: 44px;
  padding: 0;
  border: none;
  color: var(--color-accent);
  background: none;
  cursor: pointer;
  font: inherit;
}

.footer__link:hover {
  opacity: 1;
  text-decoration: underline;
  text-underline-offset: 3px;
}

.footer__icon {
  width: 1rem;
  height: 1rem;
}
</style>
