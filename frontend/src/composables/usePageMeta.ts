import type { SharingDefaults } from '../api/types/home'
import { ref, shallowRef, watch } from 'vue'
import { publicUrl } from '../utils/nav'

/** 路由切换时只保留当前页的元数据。非公开页面不输出含令牌的地址。 */
export interface PageMeta {
  title?: string
  description?: string
  image?: string | null
  url?: string
  type?: string
  article?: { published: string | null; modified: string | null }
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
export const selectedPreview = shallowRef<PagePreview>()
watch(sharing, active => { if (!active) selectedPreview.value = undefined }, { flush: 'sync' })

export function shareItem(page: PagePreview) {
  selectedPreview.value = page
  sharing.value = true
}

let defaults: SharingDefaults | undefined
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
  for (const raw of [image, defaults?.cover, ...covers]) {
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

export function formatShareTitle(title: string, site: string, template?: string) {
  if (title === site && template?.includes('{site}')) return title
  return template ? template.replace(/\{(title|site)\}/g, (_, key) => key === 'title' ? title : site) : title
}

export function makePreview(page: PageMeta, url: string): PagePreview {
  const siteName = page.siteName || brand
  const title = formatShareTitle(page.title || siteName, siteName, defaults?.title_template)
  const description = page.description?.trim() || defaults?.summary || title
  return { title, description, image: pageImage(page.image), url, siteName }
}

export function updateBrand(name:string, images: string[] = [], sharingDefaults?: SharingDefaults) {
  defaults = sharingDefaults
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
  const label = page.title || name
  document.title = publicPage && label !== name ? label + ' · ' + name : label
  if (!publicPage) return
  const url = pageAddress(page.url || location.href, page.list)
  const link = document.head.querySelector<HTMLLinkElement>('link[rel=canonical]') || document.createElement('link')
  link.rel = 'canonical'
  link.href = url
  if (!link.isConnected) document.head.appendChild(link)
  preview.value = makePreview(page, url)
  const { title, description, image } = preview.value
  updateSchema(page, preview.value)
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

// The first document may already have a server-rendered article. Keep its
// schema in sync across Vue navigations, including a change of slug.
function updateSchema(page: PageMeta, view: PagePreview) {
  const schema = document.head.querySelector<HTMLScriptElement>('#qc-schema') ?? document.createElement('script')
  schema.type = 'application/ld+json'
  schema.id = 'qc-schema'
  const title = page.title || view.siteName
  const context = 'https://schema.org'
  const url = view.url
  const data = page.article ? {
    '@context': context,
    '@graph': [{
      '@type': 'Article', headline: title, url, description: view.description, image: view.image,
      datePublished: page.article.published ?? undefined, dateModified: page.article.modified ?? undefined,
    }, {
      '@type': 'BreadcrumbList', itemListElement: [
        { '@type': 'ListItem', position: 1, name: '博客', item: new URL('./', url).href },
        { '@type': 'ListItem', position: 2, name: title, item: url },
      ],
    }],
  } : { '@context': context, '@type': 'WebPage', name: title, url }
  schema.textContent = JSON.stringify(data).replace(/</g, '\\u003c')
  if (!schema.isConnected) document.head.appendChild(schema)
}

export function resetPageMeta() {
  current = undefined
  preview.value = undefined
  sharing.value = false
  document.head.querySelectorAll('#qc-schema,meta[itemprop],meta[property^="og:"],meta[name^="twitter:"],meta[name=description],link[rel=canonical]').forEach(el => el.remove())
}
