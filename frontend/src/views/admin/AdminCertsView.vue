<script setup lang="ts">
import AdminTabBar from '../../components/AdminTabBar.vue'
import { ChevronDown, SlidersHorizontal, RefreshCw, HardDriveDownload, Settings2, Trash2, Eye, Route, Network, ShieldCheck, FileKey2, Globe2, KeyRound } from '@lucide/vue'
import { moveTabFocus } from '../../utils/tabKeys'
import SelectField from '../../components/SelectField.vue'
import ConfigReview from '../../components/ConfigReview.vue'
import DomainLinks from '../../components/DomainLinks.vue'
import AdminDisclosure from '../../components/AdminDisclosure.vue'
import { certificateDomains, matchesDomain } from '../../utils/domains'
import { useRoute, useRouter } from 'vue-router'
/**
 * 后台域名 SSL 证书、DNS 账户（含华为云 / 自定义 Webhook / Cloudflare / 阿里云 / DNSPod）与 ACME 账户管理页。
 */
import { computed, onMounted, reactive, ref } from 'vue'

import {
  certificateDownloadUrl,
  createAcmeAccount,
  createCertificate,
  createDnsAccount,
  createProxyRule,
  deleteAcmeAccount,
  deleteCertificate,
  deleteDnsAccount,
  deleteProxyRule,
  deployCertificate,
  fetchNginxSnippet,
  fetchProxyRules,
  fetchSslOverview,
  fetchSslRuntimeConfig,
  issueCertificate,
  updateAcmeAccount,
  updateCertificate,
  updateDnsAccount,
  updateProxyRule,
  updateSslRuntimeConfig,
  uploadCertificate,
  verifyDnsAccount,
  type AcmeAccount,
  type AcmeProviderCode,
  type CertKeyType,
  type DnsAccount,
  type DnsProviderCode,
  type NginxSnippetResult,
  type ProxyRule,
  type SslCertificate,
  type SslOverview,
  type SslRuntimeConfig,
} from '../../api/ssl'
import {
  createRedirect,
  deleteRedirect,
  fetchRedirects,
  runHealthProbes,
  type RedirectRule,
} from '../../api/platform'
import AdminNav from '../../components/AdminNav.vue'
import ContentPage from '../../components/ContentPage.vue'
import PageHeader from '../../components/PageHeader.vue'
import PageState from '../../components/PageState.vue'
import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
import { useToast } from '../../composables/useToast'
import { formatDateTime } from '../../utils/format'

const toast = useToast()
const dialog = useDialog()

const loading = ref(true)
const refreshing = ref(false)
const error = ref<string | null>(null)
const overview = ref<SslOverview | null>(null)
const route = useRoute()
const router = useRouter()
const domain = computed(() => String(route.query.domain ?? ''))
const activeTab = computed({
  get: () => ['dns','acme','proxy','redirects'].includes(String(route.query.tab)) ? String(route.query.tab) : 'certs',
  set: (tab: string) => { void router.replace({ query: { tab } }) },
})

const issuingIds = ref(new Set<number>())
const deployingIds = ref(new Set<number>())
const verifyingIds = ref(new Set<number>())

const certDialogRef = ref<HTMLDialogElement | null>(null)
const uploadDialogRef = ref<HTMLDialogElement | null>(null)
const detailDialogRef = ref<HTMLDialogElement | null>(null)
const dnsDialogRef = ref<HTMLDialogElement | null>(null)
const acmeDialogRef = ref<HTMLDialogElement | null>(null)

const saving = ref(false)
const certFilter = ref('')

// ---------------- 证书列表过滤 ----------------
const filteredCerts = computed(() => {
  const list = (overview.value?.certificates ?? []).filter(c =>
    !domain.value || certificateDomains(c).some(d => matchesDomain(d, domain.value) || matchesDomain(domain.value, d)))
  const kw = certFilter.value.trim().toLowerCase()
  if (!kw) return list
  return list.filter(
    (c) =>
      c.name.toLowerCase().includes(kw) ||
      c.primary_domain.toLowerCase().includes(kw) ||
      c.domains.some((d) => d.toLowerCase().includes(kw)),
  )
})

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

async function load(silent = false): Promise<void> {
  if (silent && overview.value) {
    refreshing.value = true
  } else {
    loading.value = true
  }
  error.value = null
  try {
    overview.value = await fetchSslOverview()
  } catch (err) {
    const msg = err instanceof Error ? err.message : '加载 SSL 概览失败'
    if (overview.value) toast.error(msg)
    else error.value = msg
  } finally {
    loading.value = false
    refreshing.value = false
  }
}

// ---------------- ACME 证书创建 / 编辑 ----------------
const editingCertId = ref<number | null>(null)
const certForm = reactive({
  name: '',
  domainsText: '',
  key_type: 'ec256' as CertKeyType,
  dns_account_id: 0,
  acme_account_id: 0,
  auto_renew: true,
  renew_before_days: 30,
  auto_deploy: true,
  deploy_subdir: '',
  trigger_reload: true,
  issue_immediately: true,
})

const editingCertSource = ref<'acme' | 'manual'>('acme')
const convertToAcme = ref(false)
const showAcmeFields = computed(
  () => editingCertId.value === null || editingCertSource.value === 'acme' || convertToAcme.value,
)

function openCreateCert(): void {
  editingCertId.value = null
  editingCertSource.value = 'acme'
  convertToAcme.value = false
  certForm.name = ''
  certForm.domainsText = ''
  certForm.key_type = 'ec256'
  certForm.dns_account_id = overview.value?.dns_accounts[0]?.id ?? 0
  certForm.acme_account_id = overview.value?.acme_accounts[0]?.id ?? 0
  certForm.auto_renew = true
  certForm.renew_before_days = 30
  certForm.auto_deploy = true
  certForm.deploy_subdir = ''
  certForm.trigger_reload = true
  certForm.issue_immediately = false
  certDialogRef.value?.showModal()
}

function openEditCert(cert: SslCertificate, presetConvertAcme = false): void {
  editingCertId.value = cert.id
  editingCertSource.value = cert.source === 'manual' ? 'manual' : 'acme'
  convertToAcme.value = cert.source === 'manual' && presetConvertAcme
  certForm.name = cert.name
  certForm.domainsText = certificateDomains(cert).join('\n')
  certForm.key_type = cert.key_type === 'ec384' ? 'ec384' : 'ec256'
  certForm.dns_account_id = cert.dns_account_id ?? overview.value?.dns_accounts[0]?.id ?? 0
  certForm.acme_account_id = cert.acme_account_id ?? overview.value?.acme_accounts[0]?.id ?? 0
  certForm.auto_renew = presetConvertAcme ? true : cert.auto_renew
  certForm.renew_before_days = presetConvertAcme ? cert.renew_before_days || 30 : cert.renew_before_days
  certForm.auto_deploy = cert.auto_deploy
  certForm.deploy_subdir = cert.deploy_subdir
  certForm.trigger_reload = cert.trigger_reload
  certForm.issue_immediately = false
  certDialogRef.value?.showModal()
}

async function submitCertForm(): Promise<void> {
  const domains = certForm.domainsText
    .split(/[\n,;]+/)
    .map((s) => s.trim())
    .filter(Boolean)
  if (!certForm.name.trim()) {
    toast.error('请填写证书名称')
    return
  }
  if (showAcmeFields.value) {
    if (!domains.length && (editingCertId.value === null || convertToAcme.value)) {
      toast.error('请至少填写一个域名')
      return
    }
    if (!certForm.dns_account_id || !certForm.acme_account_id) {
      toast.error('请先在对应标签页创建并选择 DNS 账户与 ACME 账户')
      return
    }
  }

  saving.value = true
  try {
    if (editingCertId.value === null) {
      await createCertificate({
        name: certForm.name.trim(),
        domains,
        key_type: certForm.key_type,
        dns_account_id: certForm.dns_account_id,
        acme_account_id: certForm.acme_account_id,
        auto_renew: certForm.auto_renew,
        renew_before_days: certForm.renew_before_days,
        auto_deploy: certForm.auto_deploy,
        deploy_subdir: certForm.deploy_subdir.trim() || undefined,
        trigger_reload: certForm.trigger_reload,
        issue_immediately: certForm.issue_immediately,
      })
      toast.success(certForm.issue_immediately ? '证书已创建并完成签发' : '证书配置已创建')
    } else if (editingCertSource.value === 'manual' && !convertToAcme.value) {
      await updateCertificate(editingCertId.value, {
        name: certForm.name.trim(),
        auto_deploy: certForm.auto_deploy,
        deploy_subdir: certForm.deploy_subdir.trim() || undefined,
        trigger_reload: certForm.trigger_reload,
      })
      toast.success('证书配置已更新')
    } else if (editingCertSource.value === 'manual' && convertToAcme.value) {
      await updateCertificate(editingCertId.value, {
        name: certForm.name.trim(),
        source: 'acme',
        domains,
        key_type: certForm.key_type,
        dns_account_id: certForm.dns_account_id,
        acme_account_id: certForm.acme_account_id,
        auto_renew: certForm.auto_renew,
        renew_before_days: certForm.renew_before_days,
        auto_deploy: certForm.auto_deploy,
        deploy_subdir: certForm.deploy_subdir.trim() || undefined,
        trigger_reload: certForm.trigger_reload,
      })
      if (certForm.issue_immediately) {
        await issueCertificate(editingCertId.value)
        toast.success('已转为 ACME 自动托管并完成立即签发')
      } else {
        toast.success('已转为 ACME 自动托管（到期前将自动续签）')
      }
    } else {
      await updateCertificate(editingCertId.value, {
        name: certForm.name.trim(),
        domains: domains.length ? domains : undefined,
        key_type: certForm.key_type,
        dns_account_id: certForm.dns_account_id,
        acme_account_id: certForm.acme_account_id,
        auto_renew: certForm.auto_renew,
        renew_before_days: certForm.renew_before_days,
        auto_deploy: certForm.auto_deploy,
        deploy_subdir: certForm.deploy_subdir.trim() || undefined,
        trigger_reload: certForm.trigger_reload,
      })
      toast.success('证书配置已更新')
    }
    certDialogRef.value?.close()
    await load(true)
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '保存证书失败')
  } finally {
    saving.value = false
  }
}

// ---------------- 手动上传 PEM ----------------
const uploadForm = reactive({
  name: '',
  fullchain_pem: '',
  privkey_pem: '',
  auto_deploy: true,
  deploy_subdir: '',
  trigger_reload: true,
})
const pemDragOver = ref(false)
const uploadFullchainName = ref('')
const uploadPrivkeyName = ref('')
const bulkPemInputRef = ref<HTMLInputElement | null>(null)
const fullchainFileRef = ref<HTMLInputElement | null>(null)
const privkeyFileRef = ref<HTMLInputElement | null>(null)

const PEM_MAX_BYTES = 256 * 1024
const PEM_CERT_BLOCK_RE = /-----BEGIN CERTIFICATE-----[\s\S]*?-----END CERTIFICATE-----/g
const PEM_KEY_BLOCK_RE = /-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z0-9 ]*PRIVATE KEY-----/
const PEM_GENERIC_NAMES = new Set([
  'fullchain',
  'cert',
  'certificate',
  'chain',
  'privkey',
  'private',
  'key',
])

function openUploadCert(): void {
  uploadForm.name = ''
  uploadForm.fullchain_pem = ''
  uploadForm.privkey_pem = ''
  uploadForm.auto_deploy = true
  uploadForm.deploy_subdir = ''
  uploadForm.trigger_reload = true
  pemDragOver.value = false
  uploadFullchainName.value = ''
  uploadPrivkeyName.value = ''
  if (bulkPemInputRef.value) bulkPemInputRef.value.value = ''
  if (fullchainFileRef.value) fullchainFileRef.value.value = ''
  if (privkeyFileRef.value) privkeyFileRef.value.value = ''
  uploadDialogRef.value?.showModal()
}

function maybeFillUploadName(filename: string): void {
  if (uploadForm.name.trim()) return
  const stem = filename.replace(/\.(pem|crt|cer|key|txt)$/i, '').trim()
  if (stem && !PEM_GENERIC_NAMES.has(stem.toLowerCase())) {
    uploadForm.name = stem
  }
}

async function readPemTextFile(file: File): Promise<string | null> {
  if (file.size > PEM_MAX_BYTES) {
    toast.error(`「${file.name}」文件过大（超过 256 KB），请确认选择的是 PEM 文本文件`)
    return null
  }
  const text = await file.text()
  if (text.includes('\0')) {
    toast.error('请上传文本格式的 PEM / CRT / KEY 文件（不支持二进制 DER / PFX）')
    return null
  }
  return text.trim()
}

async function applyPemFiles(
  files: FileList | File[],
  target: 'auto' | 'fullchain' | 'privkey',
): Promise<void> {
  const list = Array.from(files)
  if (!list.length) return

  if (target === 'fullchain') {
    const file = list[0]!
    const text = await readPemTextFile(file)
    if (text === null) return
    if (!text.includes('-----BEGIN CERTIFICATE-----')) {
      toast.error(`「${file.name}」未检测到 -----BEGIN CERTIFICATE----- 内容`)
      return
    }
    uploadForm.fullchain_pem = text
    uploadFullchainName.value = file.name
    maybeFillUploadName(file.name)
    toast.success(`已导入证书链：${file.name}`)
    return
  }

  if (target === 'privkey') {
    const file = list[0]!
    const text = await readPemTextFile(file)
    if (text === null) return
    if (!/-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----/.test(text)) {
      toast.error(`「${file.name}」未检测到有效的私钥 PEM 内容`)
      return
    }
    uploadForm.privkey_pem = text
    uploadPrivkeyName.value = file.name
    maybeFillUploadName(file.name)
    toast.success(`已导入私钥：${file.name}`)
    return
  }

  let importedCert = false
  let importedKey = false
  for (const file of list) {
    const text = await readPemTextFile(file)
    if (text === null) continue
    const certBlocks = text.match(PEM_CERT_BLOCK_RE)
    const keyMatch = text.match(PEM_KEY_BLOCK_RE)
    if (certBlocks?.length) {
      uploadForm.fullchain_pem = certBlocks.join('\n')
      uploadFullchainName.value = file.name
      importedCert = true
      maybeFillUploadName(file.name)
    }
    if (keyMatch?.[0]) {
      uploadForm.privkey_pem = keyMatch[0]
      uploadPrivkeyName.value = file.name
      importedKey = true
      maybeFillUploadName(file.name)
    }
  }

  if (importedCert && importedKey) {
    toast.success('已导入证书链与私钥')
  } else if (importedCert) {
    toast.success('已导入证书链')
  } else if (importedKey) {
    toast.success('已导入私钥')
  } else {
    toast.error('未在所选文件中识别到有效的 PEM 证书或私钥块')
  }
}

async function onBulkPemChange(event: Event): Promise<void> {
  const input = event.target as HTMLInputElement
  if (input.files?.length) {
    await applyPemFiles(input.files, 'auto')
  }
  input.value = ''
}

async function onPemDrop(event: DragEvent): Promise<void> {
  pemDragOver.value = false
  const files = event.dataTransfer?.files
  if (files?.length) {
    await applyPemFiles(files, 'auto')
  }
}

async function onSinglePemChange(event: Event, target: 'fullchain' | 'privkey'): Promise<void> {
  const input = event.target as HTMLInputElement
  if (input.files?.length) {
    await applyPemFiles(input.files, target)
  }
  input.value = ''
}

async function submitUploadCert(): Promise<void> {
  if (!uploadForm.name.trim() || !uploadForm.fullchain_pem.trim() || !uploadForm.privkey_pem.trim()) {
    toast.error('请填写名称、fullchain PEM 与私钥 PEM')
    return
  }
  saving.value = true
  try {
    await uploadCertificate({
      name: uploadForm.name.trim(),
      fullchain_pem: uploadForm.fullchain_pem,
      privkey_pem: uploadForm.privkey_pem,
      auto_deploy: uploadForm.auto_deploy,
      deploy_subdir: uploadForm.deploy_subdir.trim() || undefined,
      trigger_reload: uploadForm.trigger_reload,
    })
    toast.success('证书已上传并完成校验')
    uploadDialogRef.value?.close()
    await load(true)
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '上传证书失败')
  } finally {
    saving.value = false
  }
}

// ---------------- 签发 / 部署 / 删除 / 详情 ----------------
async function handleIssue(cert: SslCertificate): Promise<void> {
  if (issuingIds.value.has(cert.id)) return
  issuingIds.value.add(cert.id)
  try {
    await issueCertificate(cert.id)
    toast.success(`「${cert.name}」签发/续签成功`)
    await load(true)
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '签发失败')
    await load(true)
  } finally {
    issuingIds.value.delete(cert.id)
  }
}

async function handleDeploy(cert: SslCertificate): Promise<void> {
  if (deployingIds.value.has(cert.id)) return
  deployingIds.value.add(cert.id)
  try {
    const res = await deployCertificate(cert.id)
    toast.success(`已落盘至 ${res.deploy_path}`)
    await load(true)
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '部署落盘失败')
    await load(true)
  } finally {
    deployingIds.value.delete(cert.id)
  }
}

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
    await load(true)
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '删除失败')
  }
}

const detailCert = ref<SslCertificate | null>(null)
const detailSnippet = ref<NginxSnippetResult | null>(null)

async function openCertDetail(cert: SslCertificate): Promise<void> {
  detailCert.value = cert
  detailSnippet.value = null
  detailDialogRef.value?.showModal()
  try {
    detailSnippet.value = await fetchNginxSnippet(cert.id)
  } catch {
    // 片段获取失败不阻塞详情展示
  }
}

async function copyText(content: string, label: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(content)
    toast.success(`${label}已复制`)
  } catch {
    toast.error('剪贴板不可用，请手动复制')
  }
}

// ---------------- DNS 账户管理 ----------------
const editingDnsId = ref<number | null>(null)
const editingDnsAccount = ref<DnsAccount | null>(null)
const dnsForm = reactive({
  name: '',
  provider: 'huawei' as DnsProviderCode,
  remark: '',
  credentials: {} as Record<string, string>,
})

const currentDnsProviderMeta = computed(() =>
  overview.value?.dns_providers.find((p) => p.code === dnsForm.provider) ?? null,
)

function initDnsCredDefaults(provider: DnsProviderCode, existing?: DnsAccount | null): void {
  const meta = overview.value?.dns_providers.find((p) => p.code === provider)
  const next: Record<string, string> = {}
  for (const field of meta?.fields ?? []) {
    if (field.secret) {
      next[field.key] = ''
    } else if (existing && existing.provider === provider && field.key in existing.public_fields) {
      next[field.key] = existing.public_fields[field.key] ?? ''
    } else {
      next[field.key] = field.default ?? ''
    }
  }
  dnsForm.credentials = next
}

function openCreateDns(): void {
  editingDnsId.value = null
  editingDnsAccount.value = null
  dnsForm.name = ''
  dnsForm.provider = 'huawei'
  dnsForm.remark = ''
  initDnsCredDefaults('huawei', null)
  dnsDialogRef.value?.showModal()
}

function openEditDns(acc: DnsAccount): void {
  editingDnsId.value = acc.id
  editingDnsAccount.value = acc
  dnsForm.name = acc.name
  dnsForm.provider = acc.provider
  dnsForm.remark = acc.remark
  initDnsCredDefaults(acc.provider, acc)
  dnsDialogRef.value?.showModal()
}

function onDnsProviderChange(): void {
  initDnsCredDefaults(dnsForm.provider, editingDnsAccount.value)
}

async function submitDnsForm(): Promise<void> {
  if (!dnsForm.name.trim()) {
    toast.error('请填写 DNS 账户名称')
    return
  }
  saving.value = true
  try {
    if (editingDnsId.value === null) {
      await createDnsAccount({
        name: dnsForm.name.trim(),
        provider: dnsForm.provider,
        credentials: { ...dnsForm.credentials },
        remark: dnsForm.remark.trim(),
      })
      toast.success('DNS 账户已创建')
    } else {
      await updateDnsAccount(editingDnsId.value, {
        name: dnsForm.name.trim(),
        provider: dnsForm.provider,
        credentials: { ...dnsForm.credentials },
        remark: dnsForm.remark.trim(),
      })
      toast.success('DNS 账户已更新')
    }
    dnsDialogRef.value?.close()
    await load(true)
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '保存 DNS 账户失败')
  } finally {
    saving.value = false
  }
}

async function handleVerifyDns(acc: DnsAccount): Promise<void> {
  if (verifyingIds.value.has(acc.id)) return
  verifyingIds.value.add(acc.id)
  try {
    const res = await verifyDnsAccount(acc.id)
    toast.success(res.message)
    await load(true)
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '验证失败')
    await load(true)
  } finally {
    verifyingIds.value.delete(acc.id)
  }
}

async function handleDeleteDns(acc: DnsAccount): Promise<void> {
  const confirmed = await dialog.confirm({
    title: '删除 DNS 账户',
    message: `确认删除 DNS 账户「${acc.name}」吗？`,
    confirmText: '确认删除',
    tone: 'danger',
  })
  if (!confirmed) return
  try {
    await deleteDnsAccount(acc.id)
    toast.success('DNS 账户已删除')
    await load(true)
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '删除失败')
  }
}

// ---------------- ACME 账户管理 ----------------
const editingAcmeId = ref<number | null>(null)
const editingAcmeAccount = ref<AcmeAccount | null>(null)
const acmeForm = reactive({
  name: '',
  ca_provider: 'letsencrypt' as AcmeProviderCode,
  directory_url: '',
  email: '',
  eab_kid: '',
  eab_hmac_key: '',
})

const currentAcmeMeta = computed(() =>
  overview.value?.acme_providers.find((p) => p.code === acmeForm.ca_provider) ?? null,
)

function openCreateAcme(): void {
  editingAcmeId.value = null
  editingAcmeAccount.value = null
  acmeForm.name = ''
  acmeForm.ca_provider = 'letsencrypt'
  acmeForm.directory_url = 'https://acme-v02.api.letsencrypt.org/directory'
  acmeForm.email = ''
  acmeForm.eab_kid = ''
  acmeForm.eab_hmac_key = ''
  acmeDialogRef.value?.showModal()
}

function openEditAcme(acc: AcmeAccount): void {
  editingAcmeId.value = acc.id
  editingAcmeAccount.value = acc
  acmeForm.name = acc.name
  acmeForm.ca_provider = acc.ca_provider
  acmeForm.directory_url = acc.directory_url
  acmeForm.email = acc.email
  acmeForm.eab_kid = acc.eab_kid ?? ''
  acmeForm.eab_hmac_key = ''
  acmeDialogRef.value?.showModal()
}

function onAcmeProviderChange(): void {
  const meta = overview.value?.acme_providers.find((p) => p.code === acmeForm.ca_provider)
  if (meta && meta.directory_url) {
    acmeForm.directory_url = meta.directory_url
  } else if (acmeForm.ca_provider === 'custom') {
    acmeForm.directory_url = ''
  }
}

async function submitAcmeForm(): Promise<void> {
  if (!acmeForm.name.trim()) {
    toast.error('请填写 ACME 账户名称')
    return
  }
  saving.value = true
  try {
    if (editingAcmeId.value === null) {
      await createAcmeAccount({
        name: acmeForm.name.trim(),
        ca_provider: acmeForm.ca_provider,
        directory_url: acmeForm.directory_url.trim() || undefined,
        email: acmeForm.email.trim(),
        eab_kid: acmeForm.eab_kid.trim() || undefined,
        eab_hmac_key: acmeForm.eab_hmac_key.trim() || undefined,
      })
      toast.success('ACME 账户已创建（已自动生成 ECDSA P-256 账户私钥）')
    } else {
      await updateAcmeAccount(editingAcmeId.value, {
        name: acmeForm.name.trim(),
        directory_url: acmeForm.directory_url.trim() || undefined,
        email: acmeForm.email.trim(),
        eab_kid: acmeForm.eab_kid.trim() || undefined,
        eab_hmac_key: acmeForm.eab_hmac_key.trim() || undefined,
      })
      toast.success('ACME 账户已更新')
    }
    acmeDialogRef.value?.close()
    await load(true)
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '保存 ACME 账户失败')
  } finally {
    saving.value = false
  }
}

async function handleDeleteAcme(acc: AcmeAccount): Promise<void> {
  const confirmed = await dialog.confirm({
    title: '删除 ACME 账户',
    message: `确认删除 ACME 账户「${acc.name}」吗？`,
    confirmText: '确认删除',
    tone: 'danger',
  })
  if (!confirmed) return
  try {
    await deleteAcmeAccount(acc.id)
    toast.success('ACME 账户已删除')
    await load(true)
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '删除失败')
  }
}

const runtimeCfg = ref<SslRuntimeConfig | null>(null)
const runtimeDomain = ref('')
const runtimeForceHttps = ref(false)
const runtimeBlockIpDirect = ref(false)
const runtimeEnableHsts = ref(false)
const runtimeMaxBodyMb = ref(20)
const runtimeBlacklistText = ref('')
const runtimeSaving = ref(false)

async function loadRuntimeConfig(): Promise<void> {
  try {
    const cfg = await fetchSslRuntimeConfig()
    runtimeCfg.value = cfg
    runtimeDomain.value = cfg.site_domain
    runtimeForceHttps.value = cfg.force_https
    runtimeBlockIpDirect.value = cfg.block_ip_direct
    runtimeEnableHsts.value = cfg.enable_hsts
    runtimeMaxBodyMb.value = cfg.client_max_body_mb || 20
    runtimeBlacklistText.value = (cfg.ip_blacklist || []).join('\n')
  } catch {
    // 非阻断项，忽略错误
  }
}

async function saveRuntimeConfig(): Promise<void> {
  if (!runtimeDomain.value.trim()) {
    toast.error('请填写站点主域名')
    return
  }
  const blacklist = runtimeBlacklistText.value
    .split(/[\n,;]+/)
    .map((s) => s.trim())
    .filter(Boolean)
  runtimeSaving.value = true
  try {
    const updated = await updateSslRuntimeConfig({
      site_domain: runtimeDomain.value.trim(),
      force_https: runtimeForceHttps.value,
      block_ip_direct: runtimeBlockIpDirect.value,
      enable_hsts: runtimeEnableHsts.value,
      client_max_body_mb: Number(runtimeMaxBodyMb.value) || 20,
      ip_blacklist: blacklist,
    })
    runtimeCfg.value = updated
    runtimeBlacklistText.value = (updated.ip_blacklist || []).join('\n')
    toast.success(updated.reload_message || 'HTTPS 与 Nginx 配置已保存并生效')
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '更新 HTTPS 配置失败')
  } finally {
    runtimeSaving.value = false
  }
}

// ---------------- 自定义反向代理规则 ----------------
const proxyRules = ref<ProxyRule[]>([])
const matchingRules = computed(() => proxyRules.value.filter(r => !domain.value || matchesDomain(domain.value, r.domain)))
const proxyDialogRef = ref<HTMLDialogElement | null>(null)
const editingProxyId = ref<number | null>(null)
const proxyForm = reactive({
  name: '',
  domain: '',
  upstream_url: '',
  enabled: true,
  websocket: true,
  client_max_body_mb: 50,
  require_auth: false,
  health_check_path: '',
  remark: '',
})

const redirects = ref<RedirectRule[]>([])
const redirectDialogRef = ref<HTMLDialogElement | null>(null)
const redirectForm = reactive({
  name: '',
  domain: '',
  source_path: '/',
  target_url: '',
  status_code: 302,
  enabled: true,
  remark: '',
})

async function loadRedirects(): Promise<void> {
  try {
    redirects.value = await fetchRedirects()
  } catch {
    // non-blocking
  }
}

async function submitRedirect(): Promise<void> {
  try {
    await createRedirect({ ...redirectForm })
    toast.success('重定向规则已创建')
    redirectDialogRef.value?.close()
    await loadRedirects()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '创建重定向失败')
  }
}

async function removeRedirect(id: number): Promise<void> {
  if (!await dialog.confirm({ title:'删除重定向规则', message:'删除后原地址将不再跳转，无法撤销。', tone:'danger', confirmText:'确认删除' })) return
  try {
    await deleteRedirect(id)
    toast.success('已删除重定向规则')
    await loadRedirects()
  } catch (e) { toast.error(e instanceof Error ? e.message : '删除失败') }
}

async function triggerProbesNow(): Promise<void> {
  try {
    const res = await runHealthProbes()
    toast.success(`探测完成：反代 ${res.checked_proxies} 项`)
    await loadProxyRules()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '探测失败')
  }
}

async function loadProxyRules(): Promise<void> {
  try {
    proxyRules.value = await fetchProxyRules()
  } catch {
    // non-blocking
  }
  void loadRedirects()
}

function openCreateProxy(): void {
  editingProxyId.value = null
  proxyForm.name = ''
  proxyForm.domain = ''
  proxyForm.upstream_url = 'http://127.0.0.1:'
  proxyForm.enabled = true
  proxyForm.websocket = true
  proxyForm.client_max_body_mb = 50
  proxyForm.require_auth = false
  proxyForm.health_check_path = ''
  proxyForm.remark = ''
  proxyDialogRef.value?.showModal()
}

const review = ref<InstanceType<typeof ConfigReview>>()
let original: Record<string,unknown> = {}

function openEditProxy(rule: ProxyRule): void {
  editingProxyId.value = rule.id
  proxyForm.name = rule.name
  proxyForm.domain = rule.domain
  proxyForm.upstream_url = rule.upstream_url
  proxyForm.enabled = rule.enabled
  proxyForm.websocket = rule.websocket
  proxyForm.client_max_body_mb = rule.client_max_body_mb
  proxyForm.require_auth = Boolean(rule.require_auth)
  proxyForm.health_check_path = rule.health_check_path || ''
  proxyForm.remark = rule.remark
  original = { ...proxyForm }
  proxyDialogRef.value?.showModal()
}

async function submitProxyForm(): Promise<void> {
  if (!proxyForm.name.trim() || !proxyForm.domain.trim() || !proxyForm.upstream_url.trim()) {
    toast.error('请填写规则名称、域名和上游地址')
    return
  }
  if (editingProxyId.value !== null && !await review.value?.review(original, { ...proxyForm })) return
  saving.value = true
  try {
    const payload = {
      name: proxyForm.name.trim(),
      domain: proxyForm.domain.trim(),
      upstream_url: proxyForm.upstream_url.trim(),
      enabled: proxyForm.enabled,
      websocket: proxyForm.websocket,
      client_max_body_mb: Number(proxyForm.client_max_body_mb) || 50,
      require_auth: proxyForm.require_auth,
      health_check_path: proxyForm.health_check_path.trim(),
      remark: proxyForm.remark.trim(),
    }
    if (editingProxyId.value === null) {
      await createProxyRule(payload)
      toast.success('反向代理规则已创建并重载 Nginx')
    } else {
      await updateProxyRule(editingProxyId.value, payload)
      toast.success('反向代理规则已更新并重载 Nginx')
    }
    proxyDialogRef.value?.close()
    await loadProxyRules()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '保存反代规则失败')
  } finally {
    saving.value = false
  }
}

async function toggleProxyRule(rule: ProxyRule): Promise<void> {
  if (!await review.value?.review({enabled:rule.enabled}, {enabled:!rule.enabled})) return
  try {
    await updateProxyRule(rule.id, { enabled: !rule.enabled })
    toast.success(rule.enabled ? '已停用反代规则' : '已启用反代规则')
    await loadProxyRules()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '切换状态失败')
  }
}

async function handleDeleteProxy(rule: ProxyRule): Promise<void> {
  const ok = await dialog.confirm({
    title: `删除反向代理规则「${rule.name}」？`,
    message: `将移除 ${rule.domain} → ${rule.upstream_url} 的转发规则并重载 Nginx。`,
    tone: 'danger',
    confirmText: '确认删除',
  })
  if (!ok) return
  try {
    await deleteProxyRule(rule.id)
    toast.success('反向代理规则已删除')
    await loadProxyRules()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '删除反代规则失败')
  }
}

onMounted(() => {
  setPageMeta({ title: '域名证书与 DNS 账户' })
  void load()
  void loadRuntimeConfig()
  void loadProxyRules()
})
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />
    <ConfigReview ref="review" />

    <PageHeader title="域名证书">
      <div class="header-actions">
        <button class="button button--sm" type="button" :disabled="refreshing" @click="load(true)">
          {{ refreshing ? '刷新中…' : '刷新' }}
        </button>
        <button class="button button--sm" type="button" @click="openUploadCert">上传 PEM</button>
        <button class="button button--primary button--sm" type="button" @click="openCreateCert">申请新证书</button>
      </div>
    </PageHeader>
    <p v-if="domain">{{ domain }} · <RouterLink class="link" :to="{ query:{ tab:activeTab } }">清除域名筛选</RouterLink></p>

    <PageState v-if="loading && !overview" kind="loading" title="正在加载证书与账户" />
    <PageState
      v-else-if="error && !overview"
      kind="error"
      title="加载失败"
      :description="error"
      action-label="重试"
      @action="load(false)"
    />

    <template v-else-if="overview">
      <!-- 顶部统计与部署目录 -->
      <section class="card summary-strip">
        <div class="stat-mini">
          <span class="stat-mini__val">{{ overview.summary.total }}</span>
          <span class="stat-mini__label">证书总数</span>
        </div>
        <div class="stat-mini">
          <span class="stat-mini__val is-ok">{{ overview.summary.active }}</span>
          <span class="stat-mini__label">有效中</span>
        </div>
        <div class="stat-mini">
          <span class="stat-mini__val" :class="{ 'is-warn': overview.summary.expiring_soon }">{{ overview.summary.expiring_soon }}</span>
          <span class="stat-mini__label">即将到期</span>
        </div>
        <div class="stat-mini">
          <span class="stat-mini__val" :class="{ 'is-danger': overview.summary.expired + overview.summary.failed }">{{ overview.summary.expired + overview.summary.failed }}</span>
          <span class="stat-mini__label">过期 / 失败</span>
        </div>
      </section>

      <details v-if="runtimeCfg" class="card runtime-bar">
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
                v-model="runtimeDomain"
                class="runtime-input"
                type="text"
                placeholder="example.com"
                aria-label="站点主域名"
              />
            </label>
            <label class="runtime-field runtime-field--num">
              <span>最大上传体积 (MB)</span>
              <input
                v-model.number="runtimeMaxBodyMb"
                class="runtime-input"
                type="number"
                min="1"
                max="1024"
              />
            </label>
            <label class="runtime-check">
              <input v-model="runtimeForceHttps" type="checkbox" />
              <span>强制 HTTP → HTTPS (301)</span>
            </label>
            <label class="runtime-check">
              <input v-model="runtimeBlockIpDirect" type="checkbox" />
              <span>禁止 IP / 未知域名直连</span>
            </label>
            <label class="runtime-check">
              <input v-model="runtimeEnableHsts" type="checkbox" />
              <span>启用 HSTS 安全头</span>
            </label>
          </div>
          <label class="runtime-field">
            <span>IP 黑名单（每行一个 IPv4/IPv6 或 CIDR，如 <code>203.0.113.10</code> 或 <code>198.51.100.0/24</code>）</span>
            <textarea
              v-model="runtimeBlacklistText"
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

      <!-- Tabs -->
      <AdminTabBar class="cert-tabs form-tabs--compact" role="tablist" @keydown="moveTabFocus" aria-label="证书管理分组">
        <button
          class="form-tab"
          type="button"
          role="tab"
          :aria-selected="activeTab === 'certs'"
          :tabindex="activeTab === 'certs' ? 0 : -1"
          @click="activeTab = 'certs'"
        >
          <ShieldCheck aria-hidden="true" /><span class="full-label">证书列表 <small>{{ overview.certificates.length }}</small></span><span class="short-label">证书</span>
        </button>
        <button
          class="form-tab"
          type="button"
          role="tab"
          :aria-selected="activeTab === 'dns'"
          :tabindex="activeTab === 'dns' ? 0 : -1"
          @click="activeTab = 'dns'"
        >
          <Globe2 aria-hidden="true" /><span class="full-label">DNS 账户 <small>{{ overview.dns_accounts.length }}</small></span><span class="short-label">DNS</span>
        </button>
        <button
          class="form-tab"
          type="button"
          role="tab"
          :aria-selected="activeTab === 'acme'"
          :tabindex="activeTab === 'acme' ? 0 : -1"
          @click="activeTab = 'acme'"
        >
          <KeyRound aria-hidden="true" /><span class="full-label">ACME 账户 <small>{{ overview.acme_accounts.length }}</small></span><span class="short-label">ACME</span>
        </button>
        <button
          class="form-tab"
          type="button"
          role="tab"
          :aria-selected="activeTab === 'proxy'"
          :tabindex="activeTab === 'proxy' ? 0 : -1"
          @click="activeTab = 'proxy'"
        >
          <Network aria-hidden="true" /><span class="full-label">反向代理规则 <small>{{ proxyRules.length }}</small></span><span class="short-label">反代</span>
        </button>
        <button
          class="form-tab"
          type="button"
          role="tab"
          :aria-selected="activeTab === 'redirects'"
          :tabindex="activeTab === 'redirects' ? 0 : -1"
          @click="activeTab = 'redirects'"
        >
          <Route aria-hidden="true" /><span class="full-label">重定向规则 <small>{{ redirects.length }}</small></span><span class="short-label">重定向</span>
        </button>
      </AdminTabBar>

      <!-- Tab 1: 证书列表 -->
      <section v-show="activeTab === 'certs'" class="card panel-block">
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
          {{ overview.certificates.length ? '没有匹配的证书，请调整搜索条件。' : '暂无证书。可上传 PEM，或配置 DNS 与 ACME 账户后申请。' }}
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
              <button type="button" class="link-btn" @click="openCertDetail(cert)"><Eye :size="16" aria-hidden="true" />详情</button>
              <AdminDisclosure label="更多" class="cert-menu" actions>
                <button v-if="cert.source === 'acme'" type="button" :disabled="issuingIds.has(cert.id)" @click="handleIssue(cert)"><RefreshCw :size="16" aria-hidden="true" />
                  {{ issuingIds.has(cert.id) ? '签发中…' : cert.has_certificate ? '续签' : '签发' }}
                </button>
                <button v-else type="button" @click="openEditCert(cert, true)"><RefreshCw :size="16" aria-hidden="true" />转 ACME 续签</button>
                <button v-if="cert.has_certificate" type="button" :disabled="deployingIds.has(cert.id)" @click="handleDeploy(cert)"><HardDriveDownload :size="16" aria-hidden="true" />
                  {{ deployingIds.has(cert.id) ? '落盘中…' : '落盘' }}
                </button>
                <button type="button" @click="openEditCert(cert)"><Settings2 :size="16" aria-hidden="true" />编辑</button>
                <DomainLinks :domain="domain || cert.primary_domain" from="certs" />
                <button type="button" class="is-danger" @click="handleDeleteCert(cert)"><Trash2 :size="16" aria-hidden="true" />删除</button>
              </AdminDisclosure>
            </div>
          </li>
        </ul>
      </section>

      <!-- Tab 2: DNS 账户 -->
      <section v-show="activeTab === 'dns'" class="card panel-block">
        <div class="toolbar">
          <p class="muted" style="margin: 0">
            凭据经 <code>FERNET_KEY</code> 加密存储，接口永不回显明文。支持华为云 DNS、自定义 Webhook、Cloudflare、阿里云 DNS、腾讯云 DNSPod。
          </p>
          <button class="button button--primary button--sm" type="button" @click="openCreateDns">新增 DNS 账户</button>
        </div>

        <PageState v-if="!overview.dns_accounts.length" kind="empty" title="尚未添加任何 DNS 账户" />

        <div v-else class="table-wrapper" tabindex="0" role="region" aria-label="DNS 账户列表">
          <table class="data-table">
            <thead>
              <tr>
                <th>名称</th>
                <th>服务商</th>
                <th>配置摘要</th>
                <th>验证状态</th>
                <th class="num-col">引用</th>
                <th class="actions-head">操作</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="acc in overview.dns_accounts" :key="acc.id">
                <th>
                  <div class="cell-title">{{ acc.name }}</div>
                  <div v-if="acc.remark" class="muted cell-sub">{{ acc.remark }}</div>
                </th>
                <td data-label="服务商"><span class="pill pill--info">{{ acc.provider_label }}</span></td>
                <td data-label="配置摘要">
                  <div v-for="(val, key) in acc.public_fields" :key="key" class="cell-sub muted">
                    <template v-if="val">{{ key }}: {{ val }}</template>
                  </div>
                  <div v-for="(val, key) in acc.masked_secrets" :key="key" class="cell-sub muted">
                    {{ key }}: <code>{{ val }}</code>
                  </div>
                </td>
                <td data-label="验证状态">
                  <span v-if="acc.last_verify_error" class="pill pill--danger" :title="acc.last_verify_error">验证失败</span>
                  <span v-else-if="acc.last_verified_at" class="pill pill--ok">已验证</span>
                  <span v-else class="pill pill--muted">未验证</span>
                  <div v-if="acc.last_verified_at" class="muted cell-sub">{{ formatDateTime(acc.last_verified_at) }}</div>
                </td>
                <td class="num-col" data-label="引用">{{ acc.ref_count }}</td>
                <td class="actions-cell" data-label="操作">
                  <button
                    class="link-btn"
                    type="button"
                    :disabled="verifyingIds.has(acc.id)"
                    @click="handleVerifyDns(acc)"
                  >
                    {{ verifyingIds.has(acc.id) ? '验证中…' : '测试验证' }}
                  </button>
                  <button class="link-btn" type="button" @click="openEditDns(acc)">编辑</button>
                  <button class="link-btn link-btn--danger" type="button" @click="handleDeleteDns(acc)">删除</button>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>

      <!-- Tab 3: ACME 账户 -->
      <section v-show="activeTab === 'acme'" class="card panel-block">
        <div class="toolbar">
          <p class="muted" style="margin: 0">
            创建时自动通过 Rust <code>ring</code> 生成 ECDSA P-256 账户私钥并加密入库。ZeroSSL 与 Google Trust Services 需填写 EAB 凭据。
          </p>
          <button class="button button--primary button--sm" type="button" @click="openCreateAcme">新增 ACME 账户</button>
        </div>

        <PageState v-if="!overview.acme_accounts.length" kind="empty" title="尚未添加任何 ACME 账户" />

        <div v-else class="table-wrapper" tabindex="0" role="region" aria-label="ACME 账户列表">
          <table class="data-table">
            <thead>
              <tr>
                <th>名称 / 邮箱</th>
                <th>CA 提供商</th>
                <th>注册状态</th>
                <th class="num-col">引用</th>
                <th class="actions-head">操作</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="acc in overview.acme_accounts" :key="acc.id">
                <th>
                  <div class="cell-title">{{ acc.name }}</div>
                  <div class="muted cell-sub">{{ acc.email || '—' }}</div>
                </th>
                <td data-label="CA 提供商"><span class="pill pill--info">{{ acc.ca_label }}</span></td>
                <td data-label="注册状态">
                  <span class="pill" :class="acc.account_url ? 'pill--ok' : 'pill--muted'">
                    {{ acc.account_url ? '已注册' : '待注册' }}
                  </span>
                </td>
                <td class="num-col" data-label="引用">{{ acc.ref_count }}</td>
                <td class="actions-cell" data-label="操作">
                  <button class="link-btn" type="button" @click="openEditAcme(acc)">编辑</button>
                  <button class="link-btn link-btn--danger" type="button" @click="handleDeleteAcme(acc)">删除</button>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>

      <!-- Tab 4: 自定义反向代理规则 -->
      <section v-show="activeTab === 'proxy'" class="card panel-block">
        <div class="toolbar">
          <span class="muted">将同机其他服务（如 Alist / Uptime Kuma）绑定到独立域名，自动复用匹配的 SSL 证书并重载 Nginx。</span>
          <button class="button button--sm button--primary" type="button" @click="openCreateProxy">
            新增反代规则
          </button>
        </div>
        <PageState v-if="!matchingRules.length" kind="empty" title="暂无反向代理规则" />
        <div v-else class="table-wrapper">
          <table class="data-table">
            <thead>
              <tr>
                <th>名称</th>
                <th>域名</th>
                <th>上游地址</th>
                <th>WebSocket / 上传 / 鉴权</th>
                <th>健康状态</th>
                <th>状态</th>
                <th>操作</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="rule in matchingRules" :key="rule.id">
                <th scope="row" data-label="名称">
                  <strong>{{ rule.name }}</strong>
                  <p v-if="rule.remark" class="muted" style="margin: 0.15rem 0 0; font-size: 0.72rem;">{{ rule.remark }}</p>
                </th>
                <td data-label="域名"><code>{{ rule.domain }}</code><DomainLinks :domain="rule.domain" from="proxy" /></td>
                <td data-label="上游地址"><code>{{ rule.upstream_url }}</code></td>
                <td data-label="配置">
                  {{ rule.websocket ? 'WS' : 'HTTP' }} · ≤ {{ rule.client_max_body_mb }} MB
                  <span v-if="rule.require_auth" class="pill pill--warn" style="margin-left: 0.35rem;">SSO 鉴权</span>
                </td>
                <td data-label="健康">
                  <span
                    class="pill"
                    :class="rule.health_status === 'up' ? 'pill--ok' : rule.health_status === 'down' ? 'pill--danger' : 'pill--muted'"
                  >
                    {{ rule.health_status === 'up' ? `在线 ${rule.health_latency_ms ?? ''}ms` : rule.health_status === 'down' ? '离线' : '待探测' }}
                  </span>
                </td>
                <td data-label="状态">
                  <span class="pill" :class="rule.enabled ? 'pill--ok' : 'pill--muted'">
                    {{ rule.enabled ? '已启用' : '已停用' }}
                  </span>
                </td>
                <td class="actions-cell" data-label="操作">
                  <button class="link-btn" type="button" @click="triggerProbesNow">探测</button>
                  <button class="link-btn" type="button" @click="toggleProxyRule(rule)">
                    {{ rule.enabled ? '停用' : '启用' }}
                  </button>
                  <button class="link-btn" type="button" @click="openEditProxy(rule)">编辑</button>
                  <button class="link-btn link-btn--danger" type="button" @click="handleDeleteProxy(rule)">删除</button>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>

      <!-- Tab 5: 重定向规则 -->
      <section v-show="activeTab === 'redirects'" class="card panel-block">
        <div class="toolbar">
          <p class="muted" style="margin: 0">域名路径级 301 / 302 重定向规则，变更后由 Rust 网关同步 <code>.redirects.tsv</code> 并热重载 Nginx。</p>
          <button class="button button--primary button--sm" type="button" @click="redirectDialogRef?.showModal()">新增重定向</button>
        </div>
        <PageState v-if="!redirects.length" kind="empty" title="暂无重定向规则" />
        <div v-else class="table-wrapper">
          <table class="data-table">
            <thead><tr><th>名称</th><th>域名 / 源路径</th><th>目标 URL</th><th>状态码</th><th>操作</th></tr></thead>
            <tbody>
              <tr v-for="rd in redirects" :key="rd.id">
                <td>{{ rd.name }}</td>
                <td><code>{{ rd.domain || '*' }}{{ rd.source_path }}</code></td>
                <td><code>{{ rd.target_url }}</code></td>
                <td>{{ rd.status_code }}</td>
                <td><button class="link-btn link-btn--danger" type="button" @click="removeRedirect(rd.id)">删除</button></td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>
    </template>

    <dialog ref="redirectDialogRef" class="modal" aria-labelledby="rd-dialog-title">
      <form class="modal__form" @submit.prevent="submitRedirect">
        <h2 id="rd-dialog-title" class="modal__title"><Route aria-hidden="true" />新增重定向规则</h2>
        <label class="field"><span>名称</span><input v-model="redirectForm.name" class="input" required placeholder="例如：旧博客跳转" /></label>
        <div class="form-row">
          <label class="field"><span>域名</span><input v-model="redirectForm.domain" class="input" required placeholder="old.example.com" /></label>
          <div class="field"><span>状态码</span><SelectField v-model="redirectForm.status_code" aria-label="状态码"
                :options="[{ value:301, label:'301 永久重定向' }, { value:302, label:'302 临时重定向' }]" /></div>
        </div>
        <label class="field"><span>源路径</span><input v-model="redirectForm.source_path" class="input" required placeholder="/" /></label>
        <label class="field"><span>目标地址</span><input v-model="redirectForm.target_url" class="input" required placeholder="https://new.example.com" /></label>
        <div class="modal__actions">
          <button class="button" type="button" @click="redirectDialogRef?.close()">取消</button>
          <button class="button button--primary" type="submit">保存</button>
        </div>
      </form>
    </dialog>

    <!-- Dialog: 新增 / 编辑反向代理规则 -->
    <dialog ref="proxyDialogRef" class="modal" aria-labelledby="proxy-dialog-title">
      <form class="modal__form" @submit.prevent="submitProxyForm">
        <h2 id="proxy-dialog-title" class="modal__title"><Network aria-hidden="true" />{{ editingProxyId === null ? '新增反向代理规则' : '编辑反向代理规则' }}</h2>
        <label class="field">
          <span>规则名称</span>
          <input v-model="proxyForm.name" class="input" type="text" placeholder="例如：Alist 网盘" required />
        </label>
        <div class="form-row">
          <label class="field">
            <span>访问域名</span>
            <input v-model="proxyForm.domain" class="input" type="text" placeholder="pan.example.com" required />
          </label>
          <label class="field">
            <span>最大上传体积 (MB)</span>
            <input v-model.number="proxyForm.client_max_body_mb" class="input" type="number" min="1" max="2048" />
          </label>
        </div>
        <label class="field">
          <span>上游目标地址</span>
          <input v-model="proxyForm.upstream_url" class="input code-area" type="url" placeholder="http://127.0.0.1:5244" required />
        </label>
        <label class="field">
          <span>健康探测路径（可选，如 <code>/health</code>，留空探测根路径）</span>
          <input v-model="proxyForm.health_check_path" class="input" type="text" placeholder="/health" />
        </label>
        <label class="field">
          <span>备注（可选）</span>
          <input v-model="proxyForm.remark" class="input" type="text" placeholder="用途说明" />
        </label>
        <div class="checks-row">
          <label class="check"><input v-model="proxyForm.enabled" type="checkbox" /> <span>立即启用</span></label>
          <label class="check"><input v-model="proxyForm.websocket" type="checkbox" /> <span>透传 WebSocket</span></label>
          <label class="check"><input v-model="proxyForm.require_auth" type="checkbox" /> <span>统一 SSO 登录保护 (auth_request)</span></label>
        </div>
        <div class="modal__actions">
          <button class="button" type="button" @click="proxyDialogRef?.close()">取消</button>
          <button class="button button--primary" type="submit" :disabled="saving">
            {{ saving ? '保存中…' : '保存并重载' }}
          </button>
        </div>
      </form>
    </dialog>

    <!-- Dialog: 申请 / 编辑 ACME 证书 -->
    <dialog ref="certDialogRef" class="modal" aria-labelledby="cert-dialog-title">
      <form class="modal__form" @submit.prevent="submitCertForm">
        <h2 id="cert-dialog-title" class="modal__title"><ShieldCheck aria-hidden="true" />{{
            editingCertId === null
              ? '申请新 ACME 证书'
              : editingCertSource === 'manual' && convertToAcme
                ? '转为 ACME 自动续签'
                : '编辑证书配置'
          }}</h2>
        <div v-if="editingCertId !== null && editingCertSource === 'manual'" class="convert-acme-box">
          <label class="check">
            <input v-model="convertToAcme" type="checkbox" />
            <strong>转为 ACME 自动续签</strong>
          </label>
          <p class="convert-acme-box__desc">
            绑定 DNS 与 ACME 账户后将切换为自动托管；现有手动上传的证书在下次续签前会继续保持生效。
          </p>
        </div>
        <label class="field">
          <span>证书名称</span>
          <input v-model="certForm.name" class="input" type="text" placeholder="例如：主站泛域名证书" autofocus required />
        </label>
        <template v-if="showAcmeFields">
          <label class="field">
            <span>域名列表（每行一个，支持 <code>*.example.com</code>）</span>
            <textarea
              v-model="certForm.domainsText"
              class="input textarea"
              rows="3"
              placeholder="example.com&#10;*.example.com"
              required
            />
          </label>
          <div class="form-row">
            <div class="field">
              <span>DNS 账户</span>
              <SelectField v-model="certForm.dns_account_id" aria-label="DNS 账户" placeholder="请选择DNS 账户"
                :options="(overview?.dns_accounts ?? []).map(d => ({ value:d.id, label:d.name, hint:d.provider_label }))" />
            </div>
            <div class="field">
              <span>ACME 账户</span>
              <SelectField v-model="certForm.acme_account_id" aria-label="ACME 账户" placeholder="请选择ACME 账户"
                :options="(overview?.acme_accounts ?? []).map(a => ({ value:a.id, label:a.name, hint:a.ca_label }))" />
            </div>
          </div>
          <div class="form-row">
            <div class="field">
              <span>密钥算法</span>
              <SelectField v-model="certForm.key_type" aria-label="密钥算法"
                :options="[{ value:'ec256', label:'ECDSA P-256（推荐）' }, { value:'ec384', label:'ECDSA P-384' }]" />
            </div>
            <label class="field">
              <span>提前续签天数</span>
              <input v-model.number="certForm.renew_before_days" class="input" type="number" min="1" max="89" />
            </label>
          </div>
        </template>
        <label class="field">
          <span>部署子目录（可选，留空自动按主域名生成）</span>
          <input v-model="certForm.deploy_subdir" class="input" type="text" placeholder="例如 wildcard.example.com" />
        </label>
        <div class="checks-row">
          <label v-if="showAcmeFields" class="check"><input v-model="certForm.auto_renew" type="checkbox" /> <span>到期前自动续签</span></label>
          <label class="check"><input v-model="certForm.auto_deploy" type="checkbox" /> <span>签发后自动落盘</span></label>
          <label class="check"><input v-model="certForm.trigger_reload" type="checkbox" /> <span>落盘后触发重载钩子</span></label>
          <label v-if="editingCertId === null || (editingCertSource === 'manual' && convertToAcme)" class="check">
            <input v-model="certForm.issue_immediately" type="checkbox" />
            <span>{{ editingCertId === null ? '保存后立即发起签发' : '转换后立即使用 ACME 签发替换' }}</span>
          </label>
        </div>
        <div class="modal__actions">
          <button class="button" type="button" @click="certDialogRef?.close()">取消</button>
          <button class="button button--primary" type="submit" :disabled="saving">
            {{ saving ? '提交中…' : editingCertSource === 'manual' && convertToAcme ? '转换并保存' : '保存' }}
          </button>
        </div>
      </form>
    </dialog>

    <!-- Dialog: 手动上传 PEM -->
    <dialog ref="uploadDialogRef" class="modal" aria-labelledby="upload-dialog-title">
      <form class="modal__form" @submit.prevent="submitUploadCert">
        <h2 id="upload-dialog-title" class="modal__title"><FileKey2 aria-hidden="true" />手动上传 PEM 证书</h2>
        <div
          class="pem-dropzone"
          :class="{ 'is-dragover': pemDragOver }"
          role="button"
          tabindex="0"
          @click="bulkPemInputRef?.click()"
          @keydown.enter.prevent="bulkPemInputRef?.click()"
          @keydown.space.prevent="bulkPemInputRef?.click()"
          @dragover.prevent="pemDragOver = true"
          @dragleave.prevent="pemDragOver = false"
          @drop.prevent="onPemDrop"
        >
          <input
            ref="bulkPemInputRef"
            type="file"
            multiple
            accept=".pem,.crt,.cer,.key,.txt"
            class="sr-only"
            @change="onBulkPemChange"
          />
          <span>拖拽或点击选择 <code>.pem</code> / <code>.crt</code> / <code>.key</code> 文件（支持同时选证书与私钥，自动识别填入）</span>
        </div>
        <label class="field">
          <span>证书名称</span>
          <input v-model="uploadForm.name" class="input" type="text" placeholder="例如：商业证书 2026" autofocus required />
        </label>
        <div class="field">
          <div class="field__head">
            <label for="upload-fullchain-pem">Fullchain 证书链 PEM</label>
            <div class="field__head-actions">
              <span v-if="uploadFullchainName" class="pem-file-tag">{{ uploadFullchainName }}</span>
              <input
                ref="fullchainFileRef"
                type="file"
                accept=".pem,.crt,.cer,.txt"
                class="sr-only"
                @change="onSinglePemChange($event, 'fullchain')"
              />
              <button class="button button--sm" type="button" @click="fullchainFileRef?.click()">选择文件</button>
            </div>
          </div>
          <textarea
            id="upload-fullchain-pem"
            v-model="uploadForm.fullchain_pem"
            class="input textarea code-area"
            rows="5"
            placeholder="-----BEGIN CERTIFICATE-----"
            required
          />
        </div>
        <div class="field">
          <div class="field__head">
            <label for="upload-privkey-pem">私钥 PEM（将加密入库，落盘权限 0600）</label>
            <div class="field__head-actions">
              <span v-if="uploadPrivkeyName" class="pem-file-tag">{{ uploadPrivkeyName }}</span>
              <input
                ref="privkeyFileRef"
                type="file"
                accept=".pem,.key,.txt"
                class="sr-only"
                @change="onSinglePemChange($event, 'privkey')"
              />
              <button class="button button--sm" type="button" @click="privkeyFileRef?.click()">选择文件</button>
            </div>
          </div>
          <textarea
            id="upload-privkey-pem"
            v-model="uploadForm.privkey_pem"
            class="input textarea code-area"
            rows="5"
            placeholder="-----BEGIN PRIVATE KEY-----"
            required
          />
        </div>
        <label class="field">
          <span>部署子目录（可选）</span>
          <input v-model="uploadForm.deploy_subdir" class="input" type="text" placeholder="留空按证书主域名生成" />
        </label>
        <div class="checks-row">
          <label class="check"><input v-model="uploadForm.auto_deploy" type="checkbox" /> <span>上传后自动落盘</span></label>
          <label class="check"><input v-model="uploadForm.trigger_reload" type="checkbox" /> <span>落盘后触发重载钩子</span></label>
        </div>
        <div class="modal__actions">
          <button class="button" type="button" @click="uploadDialogRef?.close()">取消</button>
          <button class="button button--primary" type="submit" :disabled="saving">
            {{ saving ? '校验上传中…' : '上传并保存' }}
          </button>
        </div>
      </form>
    </dialog>

    <!-- Dialog: DNS 账户新增 / 编辑 -->
    <dialog ref="dnsDialogRef" class="modal" aria-labelledby="dns-dialog-title">
      <form class="modal__form" @submit.prevent="submitDnsForm">
        <h2 id="dns-dialog-title" class="modal__title"><Globe2 aria-hidden="true" />{{ editingDnsId === null ? '新增 DNS 账户' : '编辑 DNS 账户' }}</h2>
        <div class="form-row">
          <label class="field">
            <span>账户名称</span>
            <input v-model="dnsForm.name" class="input" type="text" placeholder="例如：华为云主账户" autofocus required />
          </label>
          <div class="field">
            <span>DNS 服务商</span>
            <SelectField v-model="dnsForm.provider" aria-label="DNS 服务商" @change="onDnsProviderChange"
                :options="(overview?.dns_providers ?? []).map(p => ({ value:p.code, label:p.label }))" />
          </div>
        </div>
        <p v-if="currentDnsProviderMeta" class="muted" style="margin: 0; font-size: var(--text-xs)">
          {{ currentDnsProviderMeta.description }}
        </p>

        <template v-for="field in currentDnsProviderMeta?.fields ?? []" :key="field.key">
          <label class="field">
            <span>
              {{ field.label }}
              <template v-if="editingDnsAccount && field.secret && editingDnsAccount.configured_secret_fields.includes(field.key)">
                <em class="muted">（已配置 {{ editingDnsAccount.masked_secrets[field.key] }}，留空保留原值）</em>
              </template>
            </span>
            <input
              v-model="dnsForm.credentials[field.key]"
              class="input"
              :type="field.secret ? 'password' : 'text'"
              :placeholder="field.placeholder || ''"
              :autocomplete="field.secret ? 'new-password' : 'off'"
            />
          </label>
        </template>

        <div v-if="dnsForm.provider === 'webhook'" class="webhook-hint">
          <strong>Webhook 回调 JSON 约定</strong>
          <p>服务端 POST JSON 到回调 URL，返回 HTTP 2xx 视为成功：</p>
          <pre>{
  "action": "verify"
}
{
  "action": "present",
  "fqdn": "_acme-challenge.example.com",
  "domain": "example.com",
  "value": "..."
}
{
  "action": "cleanup",
  "fqdn": "_acme-challenge.example.com",
  "domain": "example.com",
  "value": "...",
  "record_id": "..."
}</pre>
        </div>

        <label class="field">
          <span>备注（可选）</span>
          <input v-model="dnsForm.remark" class="input" type="text" placeholder="用途说明" />
        </label>
        <div class="modal__actions">
          <button class="button" type="button" @click="dnsDialogRef?.close()">取消</button>
          <button class="button button--primary" type="submit" :disabled="saving">
            {{ saving ? '保存中…' : '保存账户' }}
          </button>
        </div>
      </form>
    </dialog>

    <!-- Dialog: ACME 账户新增 / 编辑 -->
    <dialog ref="acmeDialogRef" class="modal" aria-labelledby="acme-dialog-title">
      <form class="modal__form" @submit.prevent="submitAcmeForm">
        <h2 id="acme-dialog-title" class="modal__title"><KeyRound aria-hidden="true" />{{ editingAcmeId === null ? '新增 ACME 账户' : '编辑 ACME 账户' }}</h2>
        <div class="form-row">
          <label class="field">
            <span>账户名称</span>
            <input v-model="acmeForm.name" class="input" type="text" placeholder="例如：Let's Encrypt 正式" autofocus required />
          </label>
          <div class="field">
            <span>CA 提供商</span>
            <SelectField v-model="acmeForm.ca_provider" aria-label="CA 提供商" :disabled="editingAcmeId !== null" @change="onAcmeProviderChange"
                :options="(overview?.acme_providers ?? []).map(p => ({ value:p.code, label:p.label }))" />
          </div>
        </div>
        <label class="field">
          <span>Directory URL</span>
          <input v-model="acmeForm.directory_url" class="input" type="url" required />
        </label>
        <label class="field">
          <span>联系邮箱（用于接收 CA 到期提醒）</span>
          <input v-model="acmeForm.email" class="input" type="email" placeholder="admin@example.com" />
        </label>
        <template v-if="currentAcmeMeta?.requires_eab || acmeForm.ca_provider === 'custom'">
          <label class="field">
            <span>EAB Key ID（ZeroSSL / GTS 必填）</span>
            <input v-model="acmeForm.eab_kid" class="input" type="text" placeholder="外部账户绑定 KID" />
          </label>
          <label class="field">
            <span>
              EAB HMAC Key（Base64URL）
              <em v-if="editingAcmeAccount?.has_eab_hmac" class="muted">（已配置，留空保留原值）</em>
            </span>
            <input v-model="acmeForm.eab_hmac_key" class="input" type="password" autocomplete="new-password" />
          </label>
        </template>
        <div class="modal__actions">
          <button class="button" type="button" @click="acmeDialogRef?.close()">取消</button>
          <button class="button button--primary" type="submit" :disabled="saving">
            {{ saving ? '保存中…' : '保存账户' }}
          </button>
        </div>
      </form>
    </dialog>

    <!-- Dialog: 证书详情 / 下载 / Nginx 片段 / 日志 -->
    <dialog ref="detailDialogRef" class="modal modal--wide" aria-labelledby="detail-dialog-title">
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
  </ContentPage>
</template>

<style scoped>
.header-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.65rem;
}
.summary-strip {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap:0; overflow-wrap:anywhere;
  margin-bottom: var(--space-5);
}
.stat-mini {
  padding: var(--space-3) var(--space-4);
  display: flex;
  flex-direction: column;
  justify-content: center;
  gap: 0.25rem;
}
.stat-mini__val {
  font-size: 1.55rem;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}
.stat-mini__label {
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}
.is-ok { color: var(--color-ok); }
.is-warn { color: var(--color-warn); }
.is-danger { color: var(--color-danger); }

.cert-tabs small { font-size:var(--text-xs); margin-left:.2rem; color:var(--color-text-muted); }
.cert-title svg { flex:none; color:var(--color-text-muted); }
.cert-title strong { min-width:0; }
.cert-actions .link-btn { display:inline-flex; align-items:center; gap:.4rem; color:var(--color-text-secondary); }
.cert-actions .link-btn:hover { color:var(--color-accent); }
@media(min-width:40.01rem) {
  .stat-mini + .stat-mini { border-left:1px solid var(--color-border-soft); }
}
@media(min-width:44.01rem) and (max-width:75rem) {
  .cert-tabs .form-tab { padding-inline:.6rem; }
  .cert-tabs .form-tab svg { display:none; }
}
.panel-block {
  padding: var(--space-5);
}
.toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  margin-bottom: 1rem;
  font-size: var(--text-xs);
}
.input {
  width: 100%;
  padding: 0.5rem 0.75rem;
  border-radius: var(--radius-sm);
  border: 1px solid var(--color-border);
  background: var(--color-input);
  color: var(--color-text);
  font-size: var(--text-sm);
}
.input--sm {
  width: min(260px, 100%);
  padding: 0.4rem 0.65rem;
}
.textarea {
  resize: vertical;
  font-family: inherit;
}
.code-area {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 0.78rem;
}
.empty-tip {
  padding: 2rem 1rem;
  text-align: center;
  color: var(--color-text-muted);
  font-size: var(--text-sm);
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
.cert-list, .cert-domains { margin: 0; padding: 0; list-style: none; }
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
.cert-title, .cert-actions, .cert-domains { display: flex; align-items: center; flex-wrap: wrap; gap: .5rem .7rem; }
.cert-domains li {
  max-width: 100%;
  font-family: ui-monospace, monospace;
  color: var(--color-text-secondary);
  font-size: .84rem;
  line-height: 1.6;
  overflow-wrap: anywhere;
  padding: .12rem .45rem;
  border-radius: var(--radius-sm);
  background: var(--color-input);
}
.cert-menu :deep(.related) { padding: .65rem; margin: 0; border-block: 1px solid var(--color-border-soft); }
@container (width < 49rem) {
  .cert-row { grid-template-columns: minmax(0, 1fr) auto; gap: .9rem; }
  .cert-identity { grid-column: 1 / -1; }
}
@container (width < 28rem) {
  .cert-row { display: flex; flex-direction: column; align-items: stretch; }
  .cert-actions { justify-content: flex-end; }
}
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
.runtime-bar__form {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.65rem;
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

.table-wrapper {
  overflow: auto;
  max-inline-size: 100%;
  container-type: inline-size;
}
.data-table {
  width: 100%;
  border-collapse: separate;
  border-spacing: 0;
  font-size: var(--text-sm);
}
.data-table thead th {
  position: sticky;
  inset-block-start: 0;
  z-index: 1;
  background: var(--color-surface);
  text-align: left;
  padding: 0.55rem 0.55rem;
  font-size: var(--text-xs);
  color: var(--color-text-dim);
  border-bottom: 1px solid var(--color-border);
  white-space: nowrap;
}
.data-table tbody th,
.data-table tbody td {
  padding: 0.6rem 0.55rem;
  text-align: left;
  vertical-align: top;
  border-bottom: 1px solid var(--color-border-soft);
}
.data-table tbody th {
  min-width: 9rem;
  white-space: normal;
  word-break: keep-all;
}
.num-col {
  text-align: center;
  white-space: nowrap;
}
.actions-head {
  text-align: right;
}
.cell-title {
  font-weight: 500;
}
.cell-sub {
  font-size: 0.75rem;
  margin-top: 0.15rem;
}
.actions-cell {
  white-space: nowrap;
  text-align: right;
}

@container (width < 640px) {
  .table-wrapper {
    overflow-x: hidden;
  }
  .data-table,
  .data-table tbody,
  .data-table tr,
  .data-table th,
  .data-table td {
    display: block;
    width: 100%;
  }
  .data-table thead {
    display: none;
  }
  .data-table tbody tr {
    display: flex;
    flex-direction: column;
    gap: 0.45rem;
    padding: 0.85rem;
    margin-bottom: 0.75rem;
    border: 1px solid var(--color-border-soft);
    border-radius: var(--radius-sm);
    background: var(--color-input);
  }
  .data-table tbody tr:last-child {
    margin-bottom: 0;
  }
  .data-table tbody th {
    min-width: 0;
    padding: 0 0 0.45rem;
    border-bottom: 1px solid var(--color-border-soft);
    word-break: break-word;
  }
  .data-table tbody td {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 0.75rem;
    padding: 0.15rem 0;
    border-bottom: none;
    text-align: right;
  }
  .data-table tbody td::before {
    content: attr(data-label);
    color: var(--color-text-dim);
    font-size: var(--text-xs);
    text-align: left;
    flex-shrink: 0;
  }
  .data-table tbody td.actions-cell {
    justify-content: flex-end;
    flex-wrap: wrap;
    gap: 0.5rem;
    padding-top: 0.5rem;
    margin-top: 0.15rem;
    border-top: 1px solid var(--color-border-soft);
  }
  .data-table tbody td.actions-cell::before {
    content: none;
  }
}
.link-btn {
  background: none;
  border: none;
  padding: 0 0.35rem;
  color: var(--color-accent);
  font-size: var(--text-xs);
  cursor: pointer;
}
.link-btn:disabled {
  opacity: 0.5;
  cursor: wait;
}
.link-btn--danger {
  color: var(--color-danger);
}

.pill {
  display: inline-flex;
  align-items: center;
  padding: 0.16rem 0.52rem;
  border-radius: var(--radius-pill);
  font-size: 0.72rem;
  font-weight: 500;
  white-space: nowrap;
}
.pill--ok { background: var(--color-ok-bg); color: var(--color-ok); border: 1px solid var(--color-ok-soft); }
.pill--warn { background: var(--color-warn-bg); color: var(--color-warn); border: 1px solid var(--color-warn-soft); }
.pill--danger { background: var(--color-danger-bg); color: var(--color-danger); border: 1px solid var(--color-danger-soft); }
.pill--info { background: var(--color-accent-soft); color: var(--color-accent); border: 1px solid var(--color-accent-border); }
.pill--muted { background: var(--color-surface-soft); color: var(--color-text-muted); border: 1px solid var(--color-border); }

/* Native <dialog> — Modern Web Guidance */
.modal {
  width: min(580px, calc(100vw - 2rem));
  max-height: calc(100vh - 2rem);
  padding: 0;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-md, 14px);
  background: var(--color-surface-modal);
  color: var(--color-text);
  box-shadow: var(--shadow-popover);
}
.modal--wide {
  width: min(720px, calc(100vw - 2rem));
}
.modal[open] {
  display: block;
}
.modal:modal {
  overscroll-behavior: contain;
}
.modal::backdrop {
  background: var(--color-overlay);
  overflow: hidden;
  overscroll-behavior: contain;
}
.modal__form {
  display: flex;
  flex-direction: column;
  gap: 0.85rem;
  padding: 1.35rem;
}
.modal__title {
  margin: 0 0 0.2rem;
  font-size: 1.15rem;
  font-weight: 600;
}
.form-row {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 0.85rem;
}
.field {
  display: flex;
  flex-direction: column;
  gap: 0.35rem;
  font-size: var(--text-xs);
  color: var(--color-text-secondary);
}
.checks-row {
  display: flex;
  flex-wrap: wrap;
  gap: 0.9rem;
  font-size: var(--text-xs);
}
.check {
  display: inline-flex;
  align-items: center;
  gap: 0.4rem;
  cursor: pointer;
}
.modal__actions {
  display: flex;
  justify-content: flex-end;
  gap: 0.65rem;
  margin-top: 0.35rem;
}
.webhook-hint {
  padding: 0.7rem 0.85rem;
  border-radius: var(--radius-sm);
  background: var(--color-input);
  border: 1px solid var(--color-border-soft);
  font-size: 0.74rem;
}
.webhook-hint p {
  margin: 0.25rem 0 0.4rem;
  color: var(--color-text-muted);
}
.webhook-hint pre {
  margin: 0;
  white-space: pre;
  overflow-x: auto;
  word-break: normal;
  font-size: 0.72rem;
  line-height: 1.45;
  color: var(--color-accent);
}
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

.convert-acme-box {
  padding: 0.7rem 0.85rem;
  border-radius: var(--radius-sm);
  border: 1px solid var(--color-accent-border);
  background: var(--color-accent-soft);
  font-size: var(--text-xs);
}
.convert-acme-box__desc {
  margin: 0.35rem 0 0;
  color: var(--color-text-secondary);
  line-height: 1.45;
}
.pem-dropzone {
  padding: 0.7rem 0.9rem;
  border: 1px dashed var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-input);
  color: var(--color-text-secondary);
  font-size: var(--text-xs);
  text-align: center;
  cursor: pointer;
  transition: border-color 0.15s ease, background 0.15s ease, color 0.15s ease;
}
.pem-dropzone:hover,
.pem-dropzone.is-dragover {
  border-color: var(--color-accent);
  background: var(--color-accent-soft);
  color: var(--color-accent);
}
.field__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
}
.field__head-actions {
  display: inline-flex;
  align-items: center;
  gap: 0.45rem;
}
.pem-file-tag {
  max-width: 11rem;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  padding: 0.1rem 0.45rem;
  border-radius: var(--radius-pill);
  background: var(--color-accent-soft);
  color: var(--color-accent);
  font-size: 0.7rem;
}
.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
  border: 0;
}

@media (max-width: 40rem) {
  .summary-strip { grid-template-columns:repeat(2,minmax(0,1fr)); }
  .panel-block { padding: 1rem; }
  .stat-mini { flex-direction: row-reverse; align-items: center; justify-content: space-between; }
  .stat-mini__val { font-size: 1.25rem; }
  .toolbar .input--sm { flex: 1; width: auto; min-width: 0; }
  .cert-menu :deep(summary) { min-height: 2.75rem; }
  .cert-menu :deep(.related a) { display:flex; align-items:center; min-height:2.75rem; }
  .runtime-bar summary span { flex-basis:100%; order:1; padding-left:1.8rem; }
  .kv-grid { grid-template-columns: minmax(0, 1fr); }
  .kv-grid dt:not(:first-child) { margin-top: .65rem; }
  .form-row { grid-template-columns: 1fr; }
}
</style>
