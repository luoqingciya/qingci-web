<script setup lang="ts">
import { ref } from 'vue'
import { ChevronDown, SlidersHorizontal } from '@lucide/vue'
import { updateSslRuntimeConfig, type SslOverview, type SslRuntimeConfig } from '../../api/ssl'
import { useToast } from '../../composables/useToast'
import { splitEntries } from './certificates'

defineProps<{ overview: SslOverview }>()
const toast = useToast()
const runtimeSaving = ref(false)
const runtimeCfg = defineModel<SslRuntimeConfig>({ required: true })
const form = ref(runtimeDraft(runtimeCfg.value))

function runtimeDraft(cfg: SslRuntimeConfig) {
  return {
    site_domain: cfg.site_domain,
    force_https: cfg.force_https,
    block_ip_direct: cfg.block_ip_direct,
    enable_hsts: cfg.enable_hsts,
    client_max_body_mb: cfg.client_max_body_mb || 20,
    blacklist: (cfg.ip_blacklist || []).join('\n'),
  }
}

async function saveRuntimeConfig() {
  if (runtimeSaving.value) return
  const { blacklist, ...draft } = form.value
  if (!draft.site_domain.trim()) {
    toast.error('请填写站点主域名')
    return
  }
  runtimeSaving.value = true
  try {
    const updated = await updateSslRuntimeConfig({
      ...draft,
      site_domain: draft.site_domain.trim(),
      client_max_body_mb: Number(draft.client_max_body_mb) || 20,
      ip_blacklist: splitEntries(blacklist),
    })
    runtimeCfg.value = updated
    form.value = runtimeDraft(updated)
    toast.success(updated.reload_message || 'HTTPS 与 Nginx 配置已保存并生效')
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '更新 HTTPS 配置失败')
  } finally {
    runtimeSaving.value = false
  }
}
</script>

<template>
  <details class="card runtime-bar">
    <summary>
      <SlidersHorizontal :size="17" aria-hidden="true" /> HTTPS 与 Nginx 设置
      <span class="muted">{{ runtimeCfg.site_domain ? runtimeCfg.site_domain + ' · ' : '' }}{{ runtimeCfg.force_https ? '已强制 HTTPS' : '未强制 HTTPS' }}</span>
      <span v-if="runtimeCfg.rp_origin_mismatch" class="is-warn">请核对 Passkey 地址</span>
      <ChevronDown class="fold-arrow" :size="16" aria-hidden="true" />
    </summary>
    <form class="runtime-form-stack" @submit.prevent="saveRuntimeConfig">
      <div class="runtime-bar__main">
        <p class="muted runtime-bar__sub">
          证书目录 <code>{{ overview.cert_dir }}</code> · {{ overview.reload_hook_configured ? '已配置自动重载' : '仅写入磁盘' }} · 每 6 小时检查续签
        </p>
        <button class="button button--sm button--primary" type="submit" :disabled="runtimeSaving">
          {{ runtimeSaving ? '应用中…' : '应用并重载 Nginx' }}
        </button>
      </div>
      <div class="runtime-controls">
        <label class="runtime-field">
          <span>站点主域名</span>
          <input
            v-model="form.site_domain"
            class="runtime-input"
            type="text"
            placeholder="example.com"
            aria-label="站点主域名"
          />
        </label>
        <label class="runtime-field runtime-field--num">
          <span>最大上传体积 (MB)</span>
          <input
            v-model.number="form.client_max_body_mb"
            class="runtime-input"
            type="number"
            min="1"
            max="1024"
          />
        </label>
        <label class="runtime-check">
          <input v-model="form.force_https" type="checkbox" />
          <span>强制 HTTP → HTTPS (301)</span>
        </label>
        <label class="runtime-check">
          <input v-model="form.block_ip_direct" type="checkbox" />
          <span>禁止 IP / 未知域名直连</span>
        </label>
        <label class="runtime-check">
          <input v-model="form.enable_hsts" type="checkbox" />
          <span>启用 HSTS 安全头</span>
        </label>
      </div>
      <label class="runtime-field">
        <span>IP 黑名单（每行一个 IPv4/IPv6 或 CIDR，如 <code>203.0.113.10</code> 或 <code>198.51.100.0/24</code>）</span>
        <textarea
          v-model="form.blacklist"
          class="runtime-input code-area"
          rows="2"
          placeholder="留空表示不启用 IP 封禁"
        />
      </label>
    </form>
    <p v-if="runtimeCfg.rp_origin_mismatch" class="runtime-warn">
      当前 <code>RP_ORIGIN={{ runtimeCfg.rp_origin }}</code>。
      <template v-if="runtimeCfg.rp_origin_dynamic_active">已兼容同一后台主机的 HTTPS 地址。</template>
      请核对浏览器地址与端口，将 <code>RP_ORIGIN</code> 更新为
      <code>{{ runtimeCfg.expected_https_origin }}</code> 后重建容器。保留原 RP ID。
    </p>
  </details>
</template>

<style scoped>
.code-area {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 0.78rem;
}
.runtime-bar {
  margin-bottom: 1rem;
  padding: .45rem 1.25rem;
  overflow-wrap: anywhere;
}
.runtime-bar summary {
  display:flex; align-items:center; flex-wrap:wrap; gap:.45rem .75rem; list-style:none;
  cursor: pointer;
  line-height: 1.7;
  padding-block: .65rem;
  font-size: var(--text-sm);
}
.runtime-bar summary::-webkit-details-marker { display:none; }
.runtime-bar summary svg:first-child { color:var(--color-accent); }
.runtime-bar summary span { font-size:var(--text-xs); color:var(--color-text-muted); }
.runtime-bar summary .is-warn { color:var(--color-warn); }
.fold-arrow { margin-left:auto; }
.runtime-bar[open] .fold-arrow { transform:rotate(180deg); }
@media(prefers-reduced-motion:no-preference) {
  .fold-arrow { transition:transform .2s var(--ease-out); }
  .runtime-bar[open] .runtime-form-stack { animation:admin-rise .2s var(--ease-out); }
}
.runtime-form-stack { padding: 1rem 0; border-top: 1px solid var(--color-border-soft); }
.runtime-bar__main {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
}
.runtime-bar__sub {
  margin: 0.2rem 0 0;
  font-size: var(--text-xs);
}
.runtime-form-stack {
  display: flex;
  flex-direction: column;
  gap: 0.7rem;
}
.runtime-controls {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-end;
  gap: 0.75rem;
}
.runtime-field {
  display: flex;
  flex-direction: column;
  gap: 0.25rem;
  font-size: var(--text-xs);
}
.runtime-field--num .runtime-input {
  min-width: 7rem;
  width: 8rem;
}
.runtime-input {
  padding: 0.4rem 0.6rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-xs);
  background: var(--color-input);
  color: var(--color-text);
  font-size: var(--text-xs);
  min-width: 12rem;
}
.runtime-check {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  font-size: var(--text-xs);
  cursor: pointer;
}
.runtime-warn {
  margin: 0;
  padding: 0.55rem 0.75rem;
  border-radius: var(--radius-xs);
  background: rgba(232, 205, 149, 0.14);
  border: 1px solid rgba(232, 205, 149, 0.35);
  color: #e8cd95;
  font-size: var(--text-xs);
  line-height: 1.5;
}

@media (max-width: 40rem) {
  .runtime-bar summary span { flex-basis:100%; order:1; padding-left:1.8rem; }
}
</style>
