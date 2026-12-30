import { describe, expect, it } from 'vitest'
import { markdownLinks } from '../composables/useMarkdown'
import { formatShareTitle } from '../composables/usePageMeta'
import { shareText } from './shareText'

describe('分享文本与站内链接检查', () => {
  const page = { title: '中文 [示例] *内容*', url: 'https://blog.example.org/notes#heading-1' }
  it('不同复制格式保留章节，标题中的 Markdown 不破坏链接', () => {
    expect(shareText('url', page)).toBe(page.url)
    expect(shareText('title', page)).toBe(page.title + '\n' + page.url)
    expect([...markdownLinks(shareText('markdown', page)).keys()]).toEqual([page.url])
    expect(formatShareTitle('清辞', '清辞', '{title} · {site}')).toBe('清辞')
    expect(formatShareTitle('文章{site}', '清辞', '{title} · {site}')).toBe('文章{site} · 清辞')
  })
  it('识别行内和引用式链接，排除代码示例', () => {
    const body = '[文章][id] ![配图](/uploads/no.png) [重复](/blog/a) `[代码](/skip)`\n\n[id]: /blog/a'
    expect([...markdownLinks(body)]).toEqual([['/blog/a', '链接'], ['/uploads/no.png', '图片']])
  })
})
