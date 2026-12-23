export function hostname(url: string) {
  try { return new URL(url).hostname.toLowerCase() } catch { return '' }
}

export function matchesDomain(pattern: string, domain: string) {
  const name = domain.toLowerCase()
  const rule = pattern.toLowerCase()
  if (rule === name) return true
  return rule.startsWith('*.') && name.endsWith(rule.slice(1)) && name.split('.').length === rule.split('.').length
}
