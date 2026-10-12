<script setup lang="ts">
import { computed } from 'vue'

import type { SiteConfig } from '../api/types'

const props = defineProps<{ config: SiteConfig | null }>()

const DEFAULT_ICP_LINK = 'https://beian.miit.gov.cn/'

const showIcp = computed(() => Boolean(props.config?.icp_enabled && props.config?.icp_number))
const showPolice = computed(() =>
  Boolean(props.config?.police_enabled && props.config?.police_number),
)
const socialLinks = computed(() => props.config?.social_links ?? [])
const footerText = computed(() => props.config?.footer_text ?? '')
</script>

<template>
  <footer class="footer">
    <div class="footer__row">
      <span v-if="footerText" class="footer__text">{{ footerText }}</span>

      <a
        v-if="showIcp"
        class="footer__link"
        :href="config?.icp_link || DEFAULT_ICP_LINK"
        target="_blank"
        rel="noopener noreferrer"
      >
        {{ config?.icp_number }}
      </a>

      <a
        v-if="showPolice"
        class="footer__link footer__link--police"
        :href="config?.police_link || '#'"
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
    </div>

    <div v-if="socialLinks.length" class="footer__row">
      <a
        v-for="link in socialLinks"
        :key="link.url"
        class="footer__link"
        :href="link.url"
        target="_blank"
        rel="noopener noreferrer"
      >
        {{ link.name }}
      </a>
    </div>
  </footer>
</template>

<style scoped>
.footer {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 0.5rem;
  padding: 1.5rem 1.25rem 2rem;
  font-size: 0.8125rem;
  color: rgba(255, 255, 255, 0.72);
  text-align: center;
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
