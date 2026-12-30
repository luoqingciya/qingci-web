/**
 * Markdown 渲染（规划书 8.3 / 13.1）。
 *
 * 安全策略（双层）：
 * 1. `html: false` —— markdown-it 不解析原始 HTML，正文里的 `<script>` 会被转义成文本；
 * 2. 渲染结果再过 DOMPurify 消毒，作为纵深防御。
 *
 * 这样即使将来放开 HTML，也不会直接产生 XSS。
 */
import DOMPurify from 'dompurify'
// 只引入常用语言子集：完整版 highlight.js 会打包约 190 种语言，
// 使详情页 chunk 膨胀到 1MB 以上（实测 1049kB）。lib/common 约 40 种，足够博客使用。
import hljs from 'highlight.js/lib/common'
import MarkdownIt from 'markdown-it'

import 'highlight.js/styles/github-dark.css'

import { buildImageSrcset } from '../utils/image'

function escapeHtml(value: string): string {
  return value
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
}

const md = new MarkdownIt({
  html: false,
  linkify: true,
  breaks: true,
  highlight(code, language) {
    // 语言名写进 data 属性：详情页据此显示语言标识，不必再解析 class
    const attr = language ? ` data-language="${escapeHtml(language)}"` : ''
    if (language && hljs.getLanguage(language)) {
      try {
        const result = hljs.highlight(code, {
          language,
          ignoreIllegals: true,
        })
        return `<pre class="hljs"${attr}><code>${result.value}</code></pre>`
      } catch {
        // 高亮失败时退回纯文本，不影响阅读
      }
    }
    return `<pre class="hljs"${attr}><code>${escapeHtml(code)}</code></pre>`
  },
})

/**
 * 给正文里的站内图片补 `srcset` 与懒加载。
 *
 * `srcset` 的推导在 `utils/image.ts`（分享时间线也用同一套，避免两处各写一遍后缀
 * 规则）；这里只负责把它落到 DOM 上。
 */
function decorateImage(node: Element): void {
  const src = node.getAttribute('src')
  const srcset = src ? buildImageSrcset(src) : null
  if (srcset) {
    node.setAttribute('srcset', srcset)
    node.setAttribute('sizes', '(max-width: 46rem) 100vw, 46rem')
  }
  // 长文里的图大多在首屏之外；懒加载顺带避免一次性解码几十张图
  node.setAttribute('loading', 'lazy')
  node.setAttribute('decoding', 'async')
}

// 用 DOMPurify 的钩子而不是「渲染完再正则改 HTML」：钩子拿到的是已解析的节点，
// 不必自己处理引号、属性顺序、自闭合这些细节。
//
// 加 `typeof` 判断：DOMPurify 在没有 DOM 的环境（node 下的单测）里导出的对象
// 不含 `addHook`，直接调用会让整个模块 import 失败。
if (typeof DOMPurify.addHook === 'function') {
  DOMPurify.addHook('afterSanitizeAttributes', (node) => {
    if (node.tagName === 'IMG') decorateImage(node)
    if (node.tagName === 'A' && node.hasAttribute('href')) {
      try {
        const url = new URL(node.getAttribute('href')!, window.location.href)
        if (['http:', 'https:'].includes(url.protocol) && url.origin !== window.location.origin) {
          node.setAttribute('data-external', '')
        }
      } catch { /* 地址无法解析时保留原排版 */ }
    }
  })
}

/** 渲染 Markdown 为可安全注入的 HTML。 */
export function renderMarkdown(source: string | null | undefined): string {
  return DOMPurify.sanitize(md.render(source ?? ''))
}

/** 目录里的一条：正文中的 h2 / h3。 */
export interface MarkdownHeading {
  /** 标题级别（2 = h2，3 = h3） */
  level: number
  /** 标题纯文本 */
  text: string
  /** 锚点 id，与渲染出的 `<h2 id="...">` 一致 */
  id: string
}

/**
 * markdown-it 的 env：插件之间靠它传递渲染期的数据。
 * 需要索引签名才能匹配 markdown-it 的 `Env` 类型。
 */
type RenderEnv = {
  headings?: MarkdownHeading[]
  [key: string]: unknown
}

/**
 * 渲染 Markdown，**同时**返回目录。
 *
 * 为什么不用「渲染完再从 HTML 里正则抠标题」：那样渲染与提取是两套逻辑，
 * 一旦 id 生成规则改了一处就会静默对不上（目录点了不跳）。这里在 markdown-it
 * 的渲染过程里直接收集 token 并写 id，两者天然一致。
 */
export function renderMarkdownWithHeadings(source: string | null | undefined): {
  html: string
  headings: MarkdownHeading[]
} {
  const env: RenderEnv = {}
  const html = DOMPurify.sanitize(md.render(source ?? '', env))
  return { html, headings: env.headings ?? [] }
}

/** 后台检查与正文共用解析器，不把示例代码或原始 HTML 当作链接。 */
export function markdownLinks(source: string) {
  const links = new Map<string, string>()
  for (const block of md.parse(source, {})) {
    for (const token of block.children ?? []) {
      if (token.type === 'image') links.set(String(token.attrGet('src') || ''), '图片')
      if (token.type === 'link_open') links.set(String(token.attrGet('href') || ''), '链接')
    }
  }
  return links
}

/**
 * 只收集目录，不产出 HTML。
 *
 * 与 `renderMarkdownWithHeadings` 走同一个 ruler，结果必然一致；单独导出是为了
 * 让单测能在 node 环境（无 DOM）下验证标题提取与 id 规则——`DOMPurify` 需要 DOM，
 * 那部分由浏览器端覆盖。
 */
export function collectHeadings(source: string | null | undefined): MarkdownHeading[] {
  const env: RenderEnv = {}
  md.render(source ?? '', env)
  return env.headings ?? []
}

// 给正文里的 h2 / h3 加锚点 id，并在 env 里登记目录。
// 只处理 h2/h3：h1 是文章标题（由页面渲染，不在正文里），h4 及以下进目录太碎。
md.core.ruler.push('heading_anchors', (state) => {
  const env = state.env as RenderEnv
  const tokens = state.tokens
  const headings: MarkdownHeading[] = []
  let index = 0

  for (let i = 0; i < tokens.length; i++) {
    const token = tokens[i]
    if (token.type !== 'heading_open') continue
    const level = Number(token.tag.slice(1))
    if (level !== 2 && level !== 3) continue

    const inline = tokens[i + 1]
    // inline token 的 `content` 是**原始 Markdown**（还带着 ** 与反引号），
    // 目录里要的是纯文本，所以从 children 里取文字与行内代码
    const text = (inline?.children ?? [])
      .filter((child) => child.type === 'text' || child.type === 'code_inline')
      .map((child) => child.content)
      .join('')
      .trim()
    if (!text) continue

    // 用序号而不是标题文本做 id：中文标题转不出稳定的 ASCII slug，
    // 而「同名标题去重」又要额外记账——序号最简单且绝不会撞。
    const id = `heading-${index++}`
    token.attrSet('id', id)
    headings.push({ level, text, id })
  }

  env.headings = headings
})

/** 供预览用的纯文本摘要（去掉标记），用于 meta description。 */
export function markdownToPlainText(source: string | null | undefined): string {
  const html = md.render(source ?? '')
  const div = document.createElement('div')
  div.innerHTML = DOMPurify.sanitize(html)
  return (div.textContent ?? '').replace(/\s+/g, ' ').trim()
}
