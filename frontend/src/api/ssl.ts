/** 后台域名 SSL 证书、DNS 账户与 ACME 账户 API。 */
import { API_BASE, http } from './client'

export type DnsProviderCode = 'huawei' | 'webhook' | 'cloudflare' | 'aliyun' | 'dnspod'
export type AcmeProviderCode =
  | 'letsencrypt'
  | 'letsencrypt_staging'
  | 'zerossl'
  | 'google_trust'
  | 'custom'
export type CertKeyType = 'ec256' | 'ec384'

export interface DnsProviderFieldMeta {
  key: string
  label: string
  secret: boolean
  required: boolean
  default?: string
  placeholder?: string
}

export interface DnsProviderMeta {
  code: DnsProviderCode
  label: string
  description: string
  fields: DnsProviderFieldMeta[]
}

export interface AcmeProviderMeta {
  code: AcmeProviderCode
  label: string
  directory_url: string
  requires_eab: boolean
}

export interface DnsAccount {
  id: number
  name: string
  provider: DnsProviderCode
  provider_label: string
  public_fields: Record<string, string>
  configured_secret_fields: string[]
  masked_secrets: Record<string, string>
  remark: string
  ref_count: number
  last_verified_at: string | null
  last_verify_error: string | null
  created_at: string
  updated_at: string
}

export interface DnsAccountPayload {
  name?: string
  provider?: DnsProviderCode
  credentials?: Record<string, string>
  remark?: string
}

export interface AcmeAccount {
  id: number
  name: string
  ca_provider: AcmeProviderCode
  ca_label: string
  directory_url: string
  email: string
  account_url: string | null
  has_account_key: boolean
  eab_kid: string | null
  has_eab_hmac: boolean
  ref_count: number
  created_at: string
  updated_at: string
}

export interface AcmeAccountPayload {
  name?: string
  ca_provider?: AcmeProviderCode
  directory_url?: string
  email?: string
  eab_kid?: string
  eab_hmac_key?: string
}

export interface SslCertificate {
  id: number
  name: string
  primary_domain: string
  domains: string[]
  source: 'acme' | 'manual' | string
  key_type: string
  status: 'pending' | 'issuing' | 'active' | 'expiring' | 'expired' | 'failed' | string
  dns_account_id: number | null
  dns_account_name: string | null
  dns_provider: string | null
  acme_account_id: number | null
  acme_account_name: string | null
  auto_renew: boolean
  renew_before_days: number
  auto_deploy: boolean
  deploy_subdir: string
  deploy_path: string
  trigger_reload: boolean
  issuer: string | null
  serial_number: string | null
  fingerprint_sha256: string | null
  not_before: string | null
  not_after: string | null
  days_remaining: number | null
  has_certificate: boolean
  last_issued_at: string | null
  last_deployed_at: string | null
  last_error: string | null
  last_log: string | null
  created_at: string
  updated_at: string
}

export interface CertificateCreatePayload {
  name: string
  domains: string[]
  key_type: CertKeyType
  dns_account_id: number
  acme_account_id: number
  auto_renew: boolean
  renew_before_days: number
  auto_deploy: boolean
  deploy_subdir?: string
  trigger_reload: boolean
  issue_immediately?: boolean
}

export interface CertificateUploadPayload {
  name: string
  fullchain_pem: string
  privkey_pem: string
  auto_deploy: boolean
  deploy_subdir?: string
  trigger_reload: boolean
}

export interface CertificateUpdatePayload {
  name?: string
  source?: 'acme' | 'manual'
  domains?: string[]
  key_type?: CertKeyType
  dns_account_id?: number
  acme_account_id?: number
  auto_renew?: boolean
  renew_before_days?: number
  auto_deploy?: boolean
  deploy_subdir?: string
  trigger_reload?: boolean
}

export interface SslOverview {
  summary: {
    total: number
    active: number
    expiring_soon: number
    expired: number
    failed: number
    pending: number
  }
  cert_dir: string
  reload_hook_configured: boolean
  dns_providers: DnsProviderMeta[]
  acme_providers: AcmeProviderMeta[]
  certificates: SslCertificate[]
  dns_accounts: DnsAccount[]
  acme_accounts: AcmeAccount[]
}

export interface NginxSnippetResult {
  subdir: string
  host_deploy_path: string
  nginx_cert_path: string
  nginx_key_path: string
  snippet: string
}

export interface SslRuntimeConfig {
  site_domain: string
  force_https: boolean
  block_ip_direct: boolean
  enable_hsts: boolean
  client_max_body_mb: number
  ip_blacklist: string[]
  active_certs_count: number
  reload_hook_configured: boolean
  rp_origin: string
  rp_origin_mismatch: boolean
  rp_origin_dynamic_active?: boolean
  expected_https_origin: string
  override_path: string
  reload_message?: string
}

export interface ProxyRule {
  id: number
  name: string
  domain: string
  upstream_url: string
  enabled: boolean
  websocket: boolean
  client_max_body_mb: number
  require_auth: boolean
  health_check_path: string
  health_status: 'unknown' | 'up' | 'down' | string
  health_latency_ms: number | null
  last_checked_at: string | null
  remark: string
  created_at: string
  updated_at: string
  reload_message?: string
}

export interface ProxyRulePayload {
  name: string
  domain: string
  upstream_url: string
  enabled: boolean
  websocket: boolean
  client_max_body_mb: number
  require_auth?: boolean
  health_check_path?: string
  remark: string
}

export function fetchSslRuntimeConfig(signal?: AbortSignal): Promise<SslRuntimeConfig> {
  return http.get<SslRuntimeConfig>('/ssl/runtime-config', { signal })
}

export function updateSslRuntimeConfig(payload: {
  site_domain: string
  force_https: boolean
  block_ip_direct?: boolean
  enable_hsts?: boolean
  client_max_body_mb?: number
  ip_blacklist?: string[]
}): Promise<SslRuntimeConfig> {
  return http.put<SslRuntimeConfig>('/ssl/runtime-config', payload)
}

export function fetchProxyRules(signal?: AbortSignal): Promise<ProxyRule[]> {
  return http.get<ProxyRule[]>('/ssl/proxy-rules', { signal })
}

export function createProxyRule(payload: ProxyRulePayload): Promise<ProxyRule> {
  return http.post<ProxyRule>('/ssl/proxy-rules', payload)
}

export function updateProxyRule(
  id: number,
  payload: Partial<ProxyRulePayload>,
): Promise<ProxyRule> {
  return http.put<ProxyRule>(`/ssl/proxy-rules/${id}`, payload)
}

export function deleteProxyRule(
  id: number,
): Promise<{ deleted_id: number; domain: string; reload_message?: string }> {
  return http.delete(`/ssl/proxy-rules/${id}`)
}

export function fetchSslOverview(signal?: AbortSignal): Promise<SslOverview> {
  return http.get<SslOverview>('/ssl/overview', { signal })
}

export function createDnsAccount(payload: Required<Pick<DnsAccountPayload, 'name' | 'provider' | 'credentials'>> & DnsAccountPayload): Promise<DnsAccount> {
  return http.post<DnsAccount>('/ssl/dns-accounts', payload)
}

export function updateDnsAccount(id: number, payload: DnsAccountPayload): Promise<DnsAccount> {
  return http.put<DnsAccount>(`/ssl/dns-accounts/${id}`, payload)
}

export function deleteDnsAccount(id: number): Promise<{ deleted_id: number }> {
  return http.delete<{ deleted_id: number }>(`/ssl/dns-accounts/${id}`)
}

export function verifyDnsAccount(id: number): Promise<{ ok: boolean; message: string; verified_at: string }> {
  return http.post<{ ok: boolean; message: string; verified_at: string }>(
    `/ssl/dns-accounts/${id}/verify`,
    {},
    { timeout: 60_000 },
  )
}

export function createAcmeAccount(payload: Required<Pick<AcmeAccountPayload, 'name' | 'ca_provider'>> & AcmeAccountPayload): Promise<AcmeAccount> {
  return http.post<AcmeAccount>('/ssl/acme-accounts', payload)
}

export function updateAcmeAccount(id: number, payload: AcmeAccountPayload): Promise<AcmeAccount> {
  return http.put<AcmeAccount>(`/ssl/acme-accounts/${id}`, payload)
}

export function deleteAcmeAccount(id: number): Promise<{ deleted_id: number }> {
  return http.delete<{ deleted_id: number }>(`/ssl/acme-accounts/${id}`)
}

export function createCertificate(payload: CertificateCreatePayload): Promise<SslCertificate> {
  return http.post<SslCertificate>('/ssl/certificates', payload, {
    timeout: payload.issue_immediately ? 300_000 : 30_000,
  })
}

export function uploadCertificate(payload: CertificateUploadPayload): Promise<SslCertificate> {
  return http.post<SslCertificate>('/ssl/certificates/upload', payload)
}

export function updateCertificate(id: number, payload: CertificateUpdatePayload): Promise<SslCertificate> {
  return http.put<SslCertificate>(`/ssl/certificates/${id}`, payload)
}

export function deleteCertificate(id: number): Promise<{ deleted_id: number }> {
  return http.delete<{ deleted_id: number }>(`/ssl/certificates/${id}`)
}

export function issueCertificate(
  id: number,
  options: { propagation_wait_secs?: number; propagation_check_doh?: boolean } = {},
): Promise<SslCertificate> {
  return http.post<SslCertificate>(`/ssl/certificates/${id}/issue`, options, {
    timeout: 300_000,
  })
}

export function deployCertificate(id: number): Promise<{
  deploy_path: string
  message: string
  certificate: SslCertificate
}> {
  return http.post(`/ssl/certificates/${id}/deploy`, {}, { timeout: 60_000 })
}

export function fetchNginxSnippet(id: number): Promise<NginxSnippetResult> {
  return http.get<NginxSnippetResult>(`/ssl/certificates/${id}/nginx-snippet`)
}

export function certificateDownloadUrl(id: number, part: 'fullchain' | 'privkey'): string {
  return `${API_BASE}/ssl/certificates/${id}/download?part=${part}`
}
