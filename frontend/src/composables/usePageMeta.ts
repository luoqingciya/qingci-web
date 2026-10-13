/**
 * 页面级 meta 管理（规划书 8.3：SEO 需要 meta 与 Open Graph）。
 *
 * SPA 无法在服务端输出 meta，因此这里在路由进入时动态写入 document.title
 * 与 description / og:* 标签。
 */

export interface PageMeta {
  title?: string
  description?: string
  image?: string | null
  url?: string
  type?: string
  /** 站点名；写入 og:site_name。缺省时用「清辞」。 */
  siteName?: string
}

/** 站点中文名缺省值，与后端 `home.service._defaults()` 保持一致。 */
const DEFAULT_SITE_NAME = '清辞'

/** 由本模块管理的标签，重复调用时复用而非堆叠。 */
const MANAGED: ReadonlyArray<readonly ['name' | 'property', string]> = [
  ['name', 'description'],
  ['property', 'og:title'],
  ['property', 'og:description'],
  ['property', 'og:image'],
  ['property', 'og:url'],
  ['property', 'og:type'],
  ['property', 'og:site_name'],
  ['name', 'twitter:card'],
]

function upsert(attr: 'name' | 'property', key: string, content: string): void {
  let element = document.head.querySelector<HTMLMetaElement>(
    `meta[${attr}="${key}"]`,
  )
  if (!element) {
    element = document.createElement('meta')
    element.setAttribute(attr, key)
    document.head.appendChild(element)
  }
  element.setAttribute('content', content)
}

export function setPageMeta(meta: PageMeta): void {
  if (meta.title) document.title = meta.title

  const pairs: Array<[string, string | null | undefined]> = [
    ['description', meta.description],
    ['og:title', meta.title],
    ['og:description', meta.description],
    ['og:image', meta.image],
    ['og:url', meta.url],
    ['og:type', meta.type ?? 'website'],
  ]

  for (const [key, value] of pairs) {
    if (!value) continue
    const attr = key.startsWith('og:') ? 'property' : 'name'
    upsert(attr, key, value)
  }
  upsert('property', 'og:site_name', meta.siteName ?? DEFAULT_SITE_NAME)
  upsert('name', 'twitter:card', meta.image ? 'summary_large_image' : 'summary')
}

/** 清空本模块管理的标签，避免路由切换后残留上一篇的 OG 信息。 */
export function resetPageMeta(): void {
  for (const [attr, key] of MANAGED) {
    if (key === 'twitter:card') continue
    document.head
      .querySelector<HTMLMetaElement>(`meta[${attr}="${key}"]`)
      ?.remove()
  }
}
