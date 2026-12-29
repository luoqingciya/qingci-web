import { ref, shallowRef } from 'vue'
import { publicUrl } from '../utils/nav'

/** 路由切换时只保留当前页的元数据。非公开页面不输出含令牌的地址。 */
export interface PageMeta {
  title?: string
  description?: string
  image?: string | null
  url?: string
  type?: string
  siteName?: string
  list?: 'blog' | 'share'
}

export interface PagePreview {
  title: string
  description: string
  image: string
  url: string
  siteName: string
}

export const preview = shallowRef<PagePreview>()
export const sharing = ref(false)
let brand = '清辞'
let covers: string[] = []
let publicPage = false
let current: PageMeta | undefined

/** 仅列表保留有效筛选和分页，去掉追踪参数、临时令牌和页内锚点。 */
export function pageAddress(address: string, list?: PageMeta['list']) {
  const url = new URL(address)
  const params = new URLSearchParams(url.search)
  url.hash = ''
  url.search = ''
  if (list) {
    if (!url.pathname.endsWith('/')) url.pathname += '/'
    for (const key of (list === 'blog' ? ['category', 'tag'] : ['mood'])) {
      const value = params.get(key)?.trim()
      if (value && !/\p{Cc}/u.test(value) && [...value].length <= (key === 'mood' ? 32 : 64)) url.searchParams.set(key, value)
    }
    const page = params.get('page') || ''
    if (/^\d+$/.test(page) && Number(page) > 1 && Number(page) <= 4294967295) {
      url.searchParams.set('page', String(Number(page)))
    }
  } else if (url.pathname !== '/') {
    url.pathname = url.pathname.replace(/\/+$/, '')
  }
  return url.href
}

function pageImage(image?: string | null) {
  const base = publicUrl()
  for (const raw of [image, ...covers]) {
    if (typeof raw !== 'string' || !raw.trim() || /[\\#\p{Cc}]/u.test(raw)) continue
    try {
      const candidate = new URL(raw, base)
      if (['http:', 'https:'].includes(candidate.protocol) && !candidate.username && !candidate.password) {
        return candidate.href
      }
    } catch { /* 继续尝试下一张封面 */ }
  }
  return publicUrl('/lake-card.jpg')
}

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

export function updateBrand(name:string, images: string[] = []) {
  brand = name
  covers = images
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
  const url = pageAddress(page.url || location.href, page.list)
  const link = document.head.querySelector<HTMLLinkElement>('link[rel=canonical]') || document.createElement('link')
  link.rel = 'canonical'
  link.href = url
  if (!link.isConnected) document.head.appendChild(link)
  const image = pageImage(page.image)
  const description = page.description?.trim() || document.title
  preview.value = { title, description, image, url, siteName: name }
  meta('description',description)
  meta('og:type', page.type || 'website')
  meta('og:site_name',name)
  meta('og:url',url)
  meta('og:locale','zh_CN')
  meta('twitter:card','summary_large_image')
  for (const prefix of ['og:', 'twitter:']) {
    meta(prefix + 'title',title)
    meta(prefix + 'description',description)
    meta(prefix + 'image',image)
  }
}

export function resetPageMeta() {
  current = undefined
  preview.value = undefined
  sharing.value = false
  document.head.querySelectorAll('meta[property^="og:"],meta[name^="twitter:"],meta[name=description],link[rel=canonical]').forEach(el => el.remove())
}
