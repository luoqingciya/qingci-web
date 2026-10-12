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
    if (language && hljs.getLanguage(language)) {
      try {
        const result = hljs.highlight(code, {
          language,
          ignoreIllegals: true,
        })
        return `<pre class="hljs"><code>${result.value}</code></pre>`
      } catch {
        // 高亮失败时退回纯文本，不影响阅读
      }
    }
    return `<pre class="hljs"><code>${escapeHtml(code)}</code></pre>`
  },
})

/** 渲染 Markdown 为可安全注入的 HTML。 */
export function renderMarkdown(source: string | null | undefined): string {
  return DOMPurify.sanitize(md.render(source ?? ''))
}

/** 供预览用的纯文本摘要（去掉标记），用于 meta description。 */
export function markdownToPlainText(source: string | null | undefined): string {
  const html = md.render(source ?? '')
  const div = document.createElement('div')
  div.innerHTML = DOMPurify.sanitize(html)
  return (div.textContent ?? '').replace(/\s+/g, ' ').trim()
}
