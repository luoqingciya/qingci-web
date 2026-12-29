<script setup lang="ts">
import { computed, ref } from 'vue'
import { Eye, HardDriveDownload, RefreshCw, Settings2, ShieldCheck, Trash2 } from '@lucide/vue'
import AdminDisclosure from '../AdminDisclosure.vue'
import DomainLinks from '../DomainLinks.vue'
import CertificateDetail from './CertificateDetail.vue'
import { deleteCertificate, deployCertificate, issueCertificate, type SslCertificate } from '../../api/ssl'
import { useDialog } from '../../composables/useDialog'
import { useToast } from '../../composables/useToast'
import { formatDateTime } from '../../utils/format'
import { certificateDomains } from '../../utils/domains'
import { filterCertificates } from './certificates'
import { useRecordAction } from './useCertActions'

const props = defineProps<{
  active: boolean
  certificates: SslCertificate[]
  domain: string
  reload: () => Promise<void>
}>()
const emit = defineEmits<{ edit: [cert: SslCertificate, convert?: boolean] }>()
const detail = ref<InstanceType<typeof CertificateDetail>>()
const toast = useToast()
const dialog = useDialog()
const certFilter = ref('')
const filteredCerts = computed(() => filterCertificates(props.certificates, props.domain, certFilter.value))

function statusMeta(status: string): { label: string; cls: string } {
  switch (status) {
    case 'active':
      return { label: '有效', cls: 'pill--ok' }
    case 'expiring':
      return { label: '即将到期', cls: 'pill--warn' }
    case 'expired':
      return { label: '已过期', cls: 'pill--danger' }
    case 'failed':
      return { label: '签发失败', cls: 'pill--danger' }
    case 'issuing':
      return { label: '签发中…', cls: 'pill--info' }
    default:
      return { label: '待签发', cls: 'pill--muted' }
  }
}

const { pending: issuingIds, run: handleIssue } = useRecordAction(async (cert: SslCertificate) => {
  await issueCertificate(cert.id)
  return `「${cert.name}」签发/续签成功`
}, '签发失败', props.reload)

const { pending: deployingIds, run: handleDeploy } = useRecordAction(async (cert: SslCertificate) => {
  const result = await deployCertificate(cert.id)
  return `已落盘至 ${result.deploy_path}`
}, '部署落盘失败', props.reload)

async function handleDeleteCert(cert: SslCertificate): Promise<void> {
  const confirmed = await dialog.confirm({
    title: '删除证书记录',
    message: `确认删除「${cert.name}」（${cert.primary_domain}）吗？已落盘到磁盘的文件不会被自动删除。`,
    confirmText: '确认删除',
    tone: 'danger',
  })
  if (!confirmed) return
  try {
    await deleteCertificate(cert.id)
    toast.success('证书记录已删除')
    await props.reload()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '删除失败')
  }
}
</script>

<template>
  <section v-if="active" class="card panel-block cert-panel">
    <div class="toolbar">
      <input
        v-model="certFilter"
        class="input input--sm"
        type="search"
        placeholder="搜索名称或域名…"
        aria-label="筛选证书"
      />
      <span class="muted" role="status">共 {{ filteredCerts.length }} 张证书</span>
    </div>

    <p v-if="!filteredCerts.length" class="empty-tip">
      {{ certificates.length ? '没有匹配的证书，请调整搜索条件。' : '暂无证书。可上传 PEM，或配置 DNS 与 ACME 账户后申请。' }}
    </p>
    <ul v-else class="cert-list" aria-label="域名证书列表">
      <li v-for="cert in filteredCerts" :key="cert.id" class="cert-row">
        <div class="cert-identity">
          <div class="cert-title">
            <ShieldCheck :size="17" aria-hidden="true" /><strong>{{ cert.name }}</strong>
            <span class="pill" :class="statusMeta(cert.status).cls">{{ statusMeta(cert.status).label }}</span>
          </div>
          <ul class="cert-domains" aria-label="覆盖域名">
            <li v-for="name in certificateDomains(cert)" :key="name">{{ name }}</li>
          </ul>
        </div>
        <div class="cert-validity">
          <span v-if="cert.not_after" :class="{
            'is-danger': (cert.days_remaining ?? 99) <= 0,
            'is-warn': (cert.days_remaining ?? 99) > 0 && (cert.days_remaining ?? 99) <= cert.renew_before_days,
          }">
            {{ formatDateTime(cert.not_after) }} 到期
            <template v-if="cert.days_remaining != null && cert.days_remaining >= 0"> · 剩余 {{ cert.days_remaining }} 天</template>
          </span>
          <span v-else>尚未签发</span>
          <span class="muted" v-if="cert.source === 'acme'">
            ACME · {{ cert.dns_account_name || '未指定 DNS' }} · {{ cert.auto_renew ? `提前 ${cert.renew_before_days} 天续签` : '手动续签' }}
          </span>
          <span v-else class="muted">手动上传</span>
        </div>
        <div class="cert-actions">
          <button type="button" class="link-btn" @click="detail?.open(cert)"><Eye :size="16" aria-hidden="true" />详情</button>
          <AdminDisclosure label="更多" class="cert-menu" actions>
            <button v-if="cert.source === 'acme'" type="button" :disabled="issuingIds.has(cert.id)" @click="handleIssue(cert)"><RefreshCw :size="16" aria-hidden="true" />
              {{ issuingIds.has(cert.id) ? '签发中…' : cert.has_certificate ? '续签' : '签发' }}
            </button>
            <button v-else type="button" @click="emit('edit', cert, true)"><RefreshCw :size="16" aria-hidden="true" />转 ACME 续签</button>
            <button v-if="cert.has_certificate" type="button" :disabled="deployingIds.has(cert.id)" @click="handleDeploy(cert)"><HardDriveDownload :size="16" aria-hidden="true" />
              {{ deployingIds.has(cert.id) ? '落盘中…' : '落盘' }}
            </button>
            <button type="button" @click="emit('edit', cert)"><Settings2 :size="16" aria-hidden="true" />编辑</button>
            <DomainLinks :domain="domain || cert.primary_domain" from="certs" />
            <button type="button" class="is-danger" @click="handleDeleteCert(cert)"><Trash2 :size="16" aria-hidden="true" />删除</button>
          </AdminDisclosure>
        </div>
      </li>
    </ul>
  </section>
  <CertificateDetail ref="detail" />
</template>

<style scoped>
.is-warn { color: var(--color-warn); }
.is-danger { color: var(--color-danger); }
.cert-title svg { flex:none; color:var(--color-text-muted); }
.cert-title strong { min-width:0; }
.cert-actions .link-btn { display:inline-flex; align-items:center; gap:.4rem; color:var(--color-text-secondary); }
.cert-actions .link-btn:hover { color:var(--color-accent); }
.input--sm {
  width: min(260px, 100%);
  padding: 0.4rem 0.65rem;
}
.empty-tip {
  padding: 2rem 1rem;
  text-align: center;
  color: var(--color-text-muted);
  font-size: var(--text-sm);
}
.cert-list { margin: 0; padding: 0; list-style: none; }
.cert-list { container-type: inline-size; font-size: var(--text-sm); }
.cert-row {
  display: grid;
  grid-template-columns: minmax(0, 1.45fr) minmax(0, 1fr) auto;
  align-items: center;
  gap: 1rem 1.6rem;
  padding: 1.35rem .25rem;
  border-top: 1px solid var(--color-border-soft);
  overflow-wrap: anywhere;
}
.cert-row:last-child { padding-bottom: .45rem; }
.cert-identity, .cert-validity { display: grid; gap: .6rem; min-width: 0; }
.cert-title, .cert-actions { display: flex; align-items: center; flex-wrap: wrap; gap: .5rem .7rem; }
.cert-menu :deep(.related) { padding: .65rem; margin: 0; border-block: 1px solid var(--color-border-soft); }
@container (width < 49rem) {
  .cert-row { grid-template-columns: minmax(0, 1fr) auto; gap: .9rem; }
  .cert-identity { grid-column: 1 / -1; }
}
@container (width < 28rem) {
  .cert-row { display: flex; flex-direction: column; align-items: stretch; }
  .cert-actions { justify-content: flex-end; }
}
@media (max-width: 40rem) {
  .toolbar .input--sm { flex: 1; width: auto; min-width: 0; }
  .cert-menu :deep(summary) { min-height: 2.75rem; }
  .cert-menu :deep(.related a) { display:flex; align-items:center; min-height:2.75rem; }
}
</style>
