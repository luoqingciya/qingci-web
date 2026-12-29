import type {
  CertificateCreatePayload, CertificateUpdatePayload, CertKeyType, DnsAccount,
  DnsProviderMeta, SslCertificate, SslOverview,
} from '../../api/ssl'
import { certificateDomains, matchesDomain } from '../../utils/domains'

export function filterCertificates(certificates: SslCertificate[], domain: string, search: string) {
  const keyword = search.trim().toLowerCase()
  if (!domain && !keyword) return certificates
  return certificates.filter(cert => {
    const names = certificateDomains(cert)
    if (domain && !names.some(d => matchesDomain(d, domain) || matchesDomain(domain, d))) return false
    return !keyword || cert.name.toLowerCase().includes(keyword) || names.some(d => d.includes(keyword))
  })
}

export function certificateDraft(overview: SslOverview | null, cert?: SslCertificate, converting = false) {
  return {
    name: cert?.name ?? '',
    domainsText: cert ? certificateDomains(cert).join('\n') : '',
    key_type: (cert?.key_type === 'ec384' ? 'ec384' : 'ec256') as CertKeyType,
    dns_account_id: cert?.dns_account_id ?? overview?.dns_accounts[0]?.id ?? 0,
    acme_account_id: cert?.acme_account_id ?? overview?.acme_accounts[0]?.id ?? 0,
    auto_renew: converting || (cert?.auto_renew ?? true),
    renew_before_days: cert?.renew_before_days || 30,
    auto_deploy: cert?.auto_deploy ?? true,
    deploy_subdir: cert?.deploy_subdir ?? '',
    trigger_reload: cert?.trigger_reload ?? true,
    issue_immediately: false,
  }
}

type SavePlan =
  | { kind: 'create'; payload: CertificateCreatePayload }
  | { kind: 'update'; id: number; payload: CertificateUpdatePayload }
  | { kind: 'convert'; id: number; payload: CertificateUpdatePayload; issue: boolean }

export function planCertificateSave(
  form: ReturnType<typeof certificateDraft>, cert: SslCertificate | undefined, convert: boolean,
): SavePlan {
  const deployment = {
    name: form.name.trim(),
    auto_deploy: form.auto_deploy,
    deploy_subdir: form.deploy_subdir.trim() || undefined,
    trigger_reload: form.trigger_reload,
  }
  if (!deployment.name) throw new Error('请填写证书名称')
  if (cert?.source === 'manual' && !convert) {
    return { kind: 'update', id: cert.id, payload: deployment }
  }
  const domains = splitEntries(form.domainsText)
  if (!domains.length && (!cert || cert.source === 'manual')) throw new Error('请至少填写一个域名')
  if (!form.dns_account_id || !form.acme_account_id) {
    throw new Error('请先在对应标签页创建并选择 DNS 账户与 ACME 账户')
  }
  const acme = {
    ...deployment, domains,
    key_type: form.key_type,
    dns_account_id: form.dns_account_id,
    acme_account_id: form.acme_account_id,
    auto_renew: form.auto_renew,
    renew_before_days: form.renew_before_days,
  }
  if (!cert) return { kind: 'create', payload: { ...acme, issue_immediately: form.issue_immediately } }
  if (cert.source === 'manual') {
    return { kind: 'convert', id: cert.id, payload: { ...acme, source: 'acme' }, issue: form.issue_immediately }
  }
  return { kind: 'update', id: cert.id, payload: { ...acme, domains: domains.length ? domains : undefined } }
}

export function splitEntries(text: string) {
  return text.split(/[\n,;]+/).map(s => s.trim()).filter(Boolean)
}

export function dnsCredentials(meta?: DnsProviderMeta, account?: Pick<DnsAccount, 'provider' | 'public_fields'>) {
  const next: Record<string, string> = {}
  if (!meta) return next
  const fields = account?.provider === meta.code ? account.public_fields : undefined
  for (const field of meta.fields) {
    next[field.key] = field.secret ? '' : fields?.[field.key] ?? field.default ?? ''
  }
  return next
}
