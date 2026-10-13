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
 * ⚠️ **`home` 区域在本地也**不带前缀：`router/index.ts` 的 `devRoutes()` 把
 * `HOME_ROUTES` 直接挂在根上（首页是 `/`、关于是 `/about`），只有 blog/share/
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

  const { protocol, hostname } = window.location
  const root = hostname.replace(AREA_HOST_PATTERN, '')
  return `${protocol}//${area}.${root}${path}`
}

/** 首页（www）区域的绝对地址。 */
export function homeUrl(path = '/'): string {
  if (import.meta.env.DEV) return path

  const { protocol, hostname } = window.location
  const root = hostname.replace(AREA_HOST_PATTERN, '')
  return `${protocol}//${HOME_HOST}.${root}${path}`
}
