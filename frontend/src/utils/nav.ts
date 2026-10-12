/**
 * 区域（板块）与 URL 推导。
 *
 * 规划书 13.2：
 * - 生产按子域名分发：www / blog / share / admin / exam；
 * - 本地按路径前缀分发：/ 、/blog 、/share 、/admin 、/exam/:token 。
 */

export type Area = 'home' | 'blog' | 'share' | 'admin' | 'exam'

const AREA_HOST_PATTERN = /^(www|blog|share|admin|exam)\./

/** 由主机名推断当前所在区域。 */
export function resolveArea(hostname: string): Area {
  const matched = AREA_HOST_PATTERN.exec(hostname)
  if (!matched) return 'home'
  const label = matched[1]
  return label === 'www' ? 'home' : (label as Area)
}

/**
 * 生成同站其它板块的绝对地址。
 *
 * 生产环境板块位于不同子域名，必须用绝对地址跳转；本地开发用路径前缀。
 */
export function areaUrl(area: 'blog' | 'share' | 'admin'): string {
  if (import.meta.env.DEV) return `/${area}`

  const { protocol, hostname } = window.location
  const root = hostname.replace(AREA_HOST_PATTERN, '')
  return `${protocol}//${area}.${root}`
}
