/** 笔记纯函数工具：Markdown 摘要提取、#标签解析与字数统计。 */

/** 最多提取的标签数，与后端 `workspace/service.py` 保持一致。 */
export const MAX_NOTE_TAGS = 20

const TAG_PATTERN = /#([^\s#，。！？；：、,.;:!?]+)/g
const EXCERPT_MAX_LEN = 140

function stripMarkdownLine(raw: string): string {
  let line = raw.trim()
  if (!line) return ''

  // 水平分隔线（--- / *** / ___）无阅读信息，忽略
  if (/^(?:-{3,}|\*{3,}|_{3,})$/.test(line)) return ''

  // 剥离块级前缀：标题、引用、任务列表、无序/有序列表
  line = line
    .replace(/^#{1,6}\s+/, '')
    .replace(/^(?:>\s*)+/, '')
    .replace(/^(?:[-*+]|\d+\.)\s+\[[ xX]\]\s+/, '')
    .replace(/^(?:[-*+]|\d+\.)\s+/, '')

  // 剥离行内图片、链接、行内代码、强调与删除线
  line = line
    .replace(/!\[([^\]]*)\]\([^)]*\)/g, (_, alt: string) => (alt.trim() ? `[图片: ${alt.trim()}]` : '[图片]'))
    .replace(/\[([^\]]+)\]\([^)]*\)/g, '$1')
    .replace(/`([^`]*)`/g, '$1')
    .replace(/(\*\*|__)(.*?)\1/g, '$2')
    .replace(/~~(.*?)~~/g, '$1')
    .replace(/(\*|_)(.*?)\1/g, '$2')
    .replace(/\s+/g, ' ')
    .trim()

  return line
}

/**
 * 从 Markdown 笔记正文中提取标题与纯文本摘要。
 *
 * 首条非空有效行作为标题（空则回退 `'无标题笔记'`），后续有效行拼接为最多 140 字的摘要。
 */
export function extractNotePreview(content: string): { title: string; excerpt: string } {
  const lines = content.split(/\r?\n/)
  const plainLines: string[] = []
  let inFence = false

  for (const raw of lines) {
    const trimmed = raw.trim()
    if (/^(?:```|~~~)/.test(trimmed)) {
      inFence = !inFence
      continue
    }
    if (inFence) continue

    const plain = stripMarkdownLine(raw)
    if (plain) plainLines.push(plain)
  }

  if (plainLines.length === 0) {
    return { title: '无标题笔记', excerpt: '' }
  }

  const [title, ...rest] = plainLines
  const joined = rest.join(' ')
  const excerpt =
    joined.length > EXCERPT_MAX_LEN ? `${joined.slice(0, EXCERPT_MAX_LEN)}…` : joined

  return { title, excerpt }
}

/**
 * 从笔记正文中实时提取 `#标签`（与后端 `extract_tags` 规则对齐）。
 */
export function extractNoteTags(content: string): string[] {
  const tags: string[] = []
  TAG_PATTERN.lastIndex = 0
  for (const match of content.matchAll(TAG_PATTERN)) {
    const tag = match[1]?.trim()
    if (tag && !tags.includes(tag)) {
      tags.push(tag)
      if (tags.length >= MAX_NOTE_TAGS) break
    }
  }
  return tags
}

/**
 * 统计非空白字符数。
 */
export function countNoteChars(content: string): number {
  return content.replace(/\s+/g, '').length
}
