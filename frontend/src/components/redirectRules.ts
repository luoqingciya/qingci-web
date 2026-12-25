import type { RedirectRulePayload } from '../api/platform'

const dnsLabel = /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/i
const forbidden = /[\s\p{Cc};"'{}|\\`$<>]/u
const reserved = /^\/(?:api|\.well-known|nginx-health|_qingci_auth)(?:\/|$)/i
const bytes = new TextEncoder()

// 与网关约定 /* 单独表示整域名，/ 仅匹配站点根路径。
export function redirectErrors(rule: RedirectRulePayload) {
  const { name, domain, source_path: path, target_url: target } = rule
  const errors: Partial<Record<'name' | 'domain' | 'source_path' | 'target_url', string>> = {}
  if (!name) errors.name = '请填写规则名称。'
  if (domain.length > 253 || !domain.split('.').every(label => dnsLabel.test(label))) {
    errors.domain = '请输入域名，例如 old.example.com，无需协议、端口和路径。'
  }
  if (path !== '/*') {
    if (!path.startsWith('/') || path.includes('//') || /[?#%*]/.test(path) || forbidden.test(path) ||
        path.split('/').some(part => part === '.' || part === '..')) {
      errors.source_path = '请用 / 开头，填写原始路径，去掉查询参数、锚点和转义字符。'
    } else if (bytes.encode(path).length > 255) {
      errors.source_path = '路径不能超过 255 字节。'
    } else if (reserved.test(path)) {
      errors.source_path = '这是系统保留路径，请换一个路径。'
    }
  }

  const relative = /^\/(?!\/)/.test(target)
  const authority = target.match(/^https?:\/\/([^/?#]+)/i)?.[1]
  if (forbidden.test(target) || /%(?![0-9a-f]{2})/i.test(target) ||
      (!relative && (!authority || authority.endsWith(':') || authority.includes('@')))) {
    errors.target_url = '请输入完整的 HTTP 或 HTTPS 地址，或以 / 开头的站内路径。'
  } else if (!errors.domain) {
    try {
      const url = new URL(target, 'https://' + domain)
      const host = relative ? domain : url.hostname.replace(/\.+$/, '')
      const decodedPath = decodeURIComponent(url.pathname).replace(/\/{2,}/g, '/')
      if (/\p{Cc}/u.test(decodedPath) || decodedPath.split('/').some(part => part === '.' || part === '..')) {
        errors.target_url = '请检查目标路径中的特殊字符。'
      } else if (path === '/*' && host === domain) {
        errors.target_url = '整域名跳转需要填写指向其他域名的完整地址。'
      } else if (host === domain && decodedPath === path) {
        errors.target_url = '目标与来源相同，会造成循环跳转。'
      } else if (bytes.encode(target).length > 1000 || (relative ? url.href.slice(url.origin.length) : url.href).length > 1000) {
        errors.target_url = '编码后的目标地址不能超过 1000 字节。'
      }
    } catch {
      errors.target_url = '请检查目标地址的域名、端口和路径。'
    }
  }
  return errors
}
