/**
 * 区域（板块）与 URL 推导。
 *
 * 规划书 13.2：
 * - 生产按子域名分发：www / blog / share / admin / exam；
 * - 本地按路径前缀分发：/ 、/blog 、/share 、/admin 、/exam/:token 。
 *
 * 两种模式下的链接写法不同，因此这里提供两组工具：
 * - `areaPath()`：用于 **同板块内** 的 RouterLink（本地带前缀，生产不带）；
 * - `areaUrl()` / `homeUrl()`：用于 **跨板块** 跳转（生产必须用绝对地址）。
 */

export type Area = 'home' | 'blog' | 'share' | 'admin' | 'exam'

const AREA_HOST_PATTERN = /^(www|blog|share|admin|exam)\./
const HOME_HOST = 'www'

/** 由主机名推断当前所在区域。 */
export function resolveArea(hostname: string): Area {
  const matched = AREA_HOST_PATTERN.exec(hostname)
  if (!matched) return 'home'
  const label = matched[1]
  return label === HOME_HOST ? 'home' : (label as Area)
}

/**
 * 同板块内跳转用的路由路径。
 *
 * ⚠️ **`home` 区域在本地也**不带前缀：`router/routes.ts` 的 `devRoutes()` 把
 * `routes.home` 直接挂在根上（首页是 `/`、关于是 `/about`），只有 blog/share/
 * admin/exam 才加 `/xxx` 前缀。早期版本对 home 也加前缀，会得到 `/home` —— 那是
 * 不存在的路由。
 */
export function areaPath(area: Area, path = '/'): string {
  const suffix = path === '/' ? '' : path
  if (!import.meta.env.DEV) return suffix || '/'
  return area === 'home' ? suffix || '/' : `/${area}${suffix}`
}

/** 跨板块跳转用的绝对地址（本地退化为路径前缀）。 */
export function areaUrl(area: Exclude<Area, 'home'>, path = ''): string {
  if (import.meta.env.DEV) return `/${area}${path}`

  const { protocol, host } = window.location
  const root = host.replace(AREA_HOST_PATTERN, '')
  return `${protocol}//${area}.${root}${path}`
}

/** 首页（www）区域的绝对地址。 */
export function homeUrl(path = '/'): string {
  if (import.meta.env.DEV) return path

  const { protocol, host } = window.location
  const root = host.replace(AREA_HOST_PATTERN, '')
  return `${protocol}//${HOME_HOST}.${root}${path}`
}

function isSitePath(value: string) {
  return value.startsWith('/') && !value.startsWith('//') && !value.includes('\\') && !/\p{Cc}/u.test(value)
}

/** 复制、分享时始终生成绝对网址，保留开发环境和自定义部署的端口。 */
export function publicUrl(path = '/'): string {
  if (!isSitePath(path)) throw new TypeError('需要主站路径')
  return new URL(homeUrl(path), window.location.origin).href
}

function postSuffix(slug: string | number) {
  return '/' + encodeURIComponent(String(slug))
}

export function postPath(slug: string | number): string {
  return areaPath('blog', postSuffix(slug))
}

export function postUrl(slug: string | number): string {
  return new URL(areaUrl('blog', postSuffix(slug)), window.location.origin).href
}

export function examUrl(token: string): string {
  return new URL(areaUrl('exam', '/' + encodeURIComponent(token)), window.location.origin).href
}

/** 查询面板也会在博客、动态子域打开。站内服务路径统一以主站为基准。 */
export function portalHref(value: string): string | undefined {
  const url = value.trim()
  if (isSitePath(url)) return publicUrl(url)
  if (!/^https?:\/\/[^/]/i.test(url) || url.includes('\\') || /\p{Cc}/u.test(url)) return
  try {
    return new URL(url).href
  } catch {
    return
  }
}

/** 页脚与「关于」共用社交链接规则，另支持邮件地址。 */
export function contactHref(value: string | null | undefined): string | undefined {
  const url = value?.trim()
  if (!url) return
  return /^mailto:[^?\s]/i.test(url) && !/\p{Cc}/u.test(url) ? url : portalHref(url)
}

/** 历史版本把粘贴和投递地址复制到了管理子域。仅兼容这两种单段链接。 */
export function legacyToolUrl(path: string): string | undefined {
  if (import.meta.env.DEV || resolveArea(window.location.hostname) !== 'admin') return
  if (/^\/(?:p|d)\/[\w-]+\/?(?:[?#].*)?$/.test(path) && isSitePath(path)) return publicUrl(path)
}
