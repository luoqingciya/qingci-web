/** 路由切换时只保留当前页的元数据。非公开页面不输出含令牌的地址。 */
export interface PageMeta {
  title?: string
  description?: string
  image?: string | null
  url?: string
  type?: string
  siteName?: string
}

let brand = '清辞'
let publicPage = false
let current: PageMeta | undefined

function meta(key:string, value?:string) {
  const attr = key.startsWith('og:') ? 'property' : 'name'
  let el = document.head.querySelector<HTMLMetaElement>('meta[' + attr + '="' + key + '"]')
  if (!value) { el?.remove(); return }
  if (!el) {
    el = document.createElement('meta')
    el.setAttribute(attr,key)
    document.head.appendChild(el)
  }
  el.content = value
}

export function updateBrand(name:string) {
  brand = name
  if (current) setPageMeta(current)
}

export function refreshPageMeta() {
  if (publicPage && current) setPageMeta(current)
}

export function beginPage(isPublic:boolean) {
  publicPage = isPublic
  resetPageMeta()
  meta('robots', isPublic ? undefined : 'noindex,nofollow')
}

export function setPageMeta(page:PageMeta) {
  current = page
  const name = page.siteName || brand
  const title = page.title || name
  document.title = publicPage && title !== name ? title + ' · ' + name : title
  if (!publicPage) return
  const url = new URL(page.url || location.href)
  url.hash = ''
  for (const param of Array.from(url.searchParams.keys())) {
    if (!['page','category','tag','mood'].includes(param)) url.searchParams.delete(param)
  }
  const link = document.head.querySelector<HTMLLinkElement>('link[rel=canonical]') || document.createElement('link')
  link.rel = 'canonical'
  link.href = url.href
  if (!link.isConnected) document.head.appendChild(link)
  let image = new URL('/lake-card.jpg',location.origin).href
  if (page.image) {
    try {
      const candidate = new URL(page.image, location.origin)
      if (['http:', 'https:'].includes(candidate.protocol)) image = candidate.href
    } catch { /* 无效地址回退到默认封面 */ }
  }
  const description = page.description || document.title
  meta('description',description)
  meta('og:type', page.type || 'website')
  meta('og:site_name',name)
  meta('og:url',url.href)
  meta('twitter:card','summary_large_image')
  for (const prefix of ['og:', 'twitter:']) {
    meta(prefix + 'title',title)
    meta(prefix + 'description',description)
    meta(prefix + 'image',image)
  }
}

export function resetPageMeta() {
  current = undefined
  document.head.querySelectorAll('meta[property^="og:"],meta[name^="twitter:"],meta[name=description],link[rel=canonical]').forEach(el => el.remove())
}
