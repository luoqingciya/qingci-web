import { API_BASE } from '../api/client'

type Link = { saveData?: boolean; effectiveType?: string }
export function backgroundSource(url: string, width: number, connection?: Link) {
  const low = connection?.saveData || /^(slow-)?2g$/.test(connection?.effectiveType ?? '')
  if (width > 768 && !low) return url
  const name = /^\/uploads\/site\/\d{4}\/\d{2}\/([\w-]{32}\.webp)$/.exec(url)?.[1]
  return name ? API_BASE + '/home/background/' + name : url
}
