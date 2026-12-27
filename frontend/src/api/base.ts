/** 网关、Vite 代理与浏览器直接访问的接口共用同一版本前缀。 */
export const API_PREFIX = '/api/v1'

export function apiBase(configured?: string): string {
  const base = configured?.trim().replace(/\/+$/, '') ?? ''
  if (base.endsWith(API_PREFIX)) return base
  // 旧构建参数可能带有 /api，保留它之前的反向代理路径。
  if (/^(?:https?:)?\/\/[^/]+$/i.test(base)) return base + API_PREFIX
  return base.replace(/\/api$/, '') + API_PREFIX
}
