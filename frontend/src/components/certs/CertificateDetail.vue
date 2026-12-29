<script setup lang="ts">
import { ref, shallowRef } from 'vue'
import { certificateDownloadUrl, fetchNginxSnippet, type NginxSnippetResult, type SslCertificate } from '../../api/ssl'
import { useToast } from '../../composables/useToast'
import { certificateDomains } from '../../utils/domains'
import { formatDateTime } from '../../utils/format'

const toast = useToast()
const modal = ref<HTMLDialogElement>()
const detailCert = shallowRef<SslCertificate>()
const detailSnippet = shallowRef<NginxSnippetResult>()
let request = 0

async function open(cert: SslCertificate) {
  const id = ++request
  detailCert.value = cert
  detailSnippet.value = undefined
  modal.value?.showModal()
  try {
    const snippet = await fetchNginxSnippet(cert.id)
    if (id === request) detailSnippet.value = snippet
  } catch {
    // 片段获取失败不阻塞详情展示
  }
}

function close() {
  if (modal.value?.open) return
  request++
  detailCert.value = undefined
  detailSnippet.value = undefined
}

async function copyText(content: string, label: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(content)
    toast.success(`${label}已复制`)
  } catch {
    toast.error('剪贴板不可用，请手动复制')
  }
}

defineExpose({ open })
</script>

<template>
  <dialog ref="modal" @close="close" class="cert-dialog modal modal--wide" aria-labelledby="detail-dialog-title">
    <div v-if="detailCert" class="modal__form">
      <h1 id="detail-dialog-title" class="modal__title">{{ detailCert.name }}</h1>
      <dl class="kv-grid">
        <dt>覆盖域名</dt>
        <dd>
          <ul class="cert-domains">
            <li v-for="name in certificateDomains(detailCert)" :key="name">{{ name }}</li>
          </ul>
        </dd>
        <dt>颁发机构</dt><dd>{{ detailCert.issuer || '—' }}</dd>
        <dt>有效期</dt>
        <dd>
          <template v-if="detailCert.not_before && detailCert.not_after">
            {{ formatDateTime(detailCert.not_before) }} 至 {{ formatDateTime(detailCert.not_after) }}
            （剩余 {{ detailCert.days_remaining }} 天）
          </template>
          <template v-else>尚未签发</template>
        </dd>
        <dt>序列号</dt><dd><code>{{ detailCert.serial_number || '—' }}</code></dd>
        <dt>SHA-256 指纹</dt><dd><code class="break-all">{{ detailCert.fingerprint_sha256 || '—' }}</code></dd>
        <dt>落盘路径</dt><dd><code>{{ detailCert.deploy_path }}</code></dd>
      </dl>

      <div v-if="detailCert.has_certificate" class="download-row">
        <a class="button button--sm" :href="certificateDownloadUrl(detailCert.id, 'fullchain')" download>
          下载 fullchain.pem
        </a>
        <a class="button button--sm" :href="certificateDownloadUrl(detailCert.id, 'privkey')" download>
          下载 privkey.pem
        </a>
      </div>

      <div v-if="detailSnippet" class="code-box">
        <div class="code-box__head">
          <span>Nginx HTTPS 配置片段</span>
          <button class="link-btn" type="button" @click="copyText(detailSnippet.snippet, 'Nginx 配置')">复制</button>
        </div>
        <pre>{{ detailSnippet.snippet }}</pre>
      </div>

      <div v-if="detailCert.last_error" class="error-box">
        <strong>最近错误：</strong>{{ detailCert.last_error }}
      </div>

      <div v-if="detailCert.last_log" class="code-box">
        <div class="code-box__head">
          <span>签发 / 部署日志</span>
          <button class="link-btn" type="button" @click="copyText(detailCert.last_log!, '日志')">复制</button>
        </div>
        <pre class="log-pre">{{ detailCert.last_log }}</pre>
      </div>

      <form method="dialog" class="modal__actions">
        <button class="button button--primary" value="close" autofocus>关闭</button>
      </form>
    </div>
  </dialog>
</template>

<style scoped>
.kv-grid {
  display: grid;
  grid-template-columns: 6.5rem minmax(0, 1fr);
  gap: 0.45rem 0.75rem;
  margin: 0;
  font-size: var(--text-xs);
}
.kv-grid dt { color: var(--color-text-dim); }
.kv-grid dd { margin: 0; overflow-wrap: anywhere; }
.break-all { word-break: break-all; }
.download-row {
  display: flex;
  flex-wrap: wrap;
  gap: 0.65rem;
}
.code-box {
  border-radius: var(--radius-sm);
  background: var(--color-input);
  border: 1px solid var(--color-border-soft);
  padding: 0.65rem 0.8rem;
}
.code-box__head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  margin-bottom: 0.45rem;
  font-size: var(--text-xs);
  color: var(--color-text-muted);
}
.code-box pre {
  margin: 0;
  overflow-x: auto;
  font-size: 0.74rem;
  line-height: 1.5;
  white-space: pre-wrap;
  word-break: break-word;
}
.log-pre {
  max-height: 220px;
  overflow-y: auto;
}
.error-box {
  padding: 0.65rem 0.8rem;
  border-radius: var(--radius-sm);
  background: var(--color-danger-bg);
  border: 1px solid var(--color-danger-soft);
  color: var(--color-danger);
  font-size: var(--text-xs);
  word-break: break-word;
}
@media (max-width: 40rem) {
  .kv-grid { grid-template-columns: minmax(0, 1fr); }
  .kv-grid dt:not(:first-child) { margin-top: .65rem; }
}
</style>
