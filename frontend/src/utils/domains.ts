export function hostname(url: string) {
  try { return new URL(url).hostname.toLowerCase() } catch { return '' }
}

export function matchesDomain(pattern: string, domain: string) {
  const name = domain.toLowerCase()
  const rule = pattern.toLowerCase()
  if (rule === name) return true
  return rule.startsWith('*.') && name.endsWith(rule.slice(1)) && name.split('.').length === rule.split('.').length
}

// 部分旧记录将主域名单独存储。保留通配符和裸域名，按 DNS 名称去重。
export function certificateDomains(cert: { primary_domain: string; domains: string[] }) {
  return [...new Set([cert.primary_domain, ...cert.domains].map(d => d.trim().toLowerCase()).filter(Boolean))]
}
