import { describe, expect, it } from 'vitest'

import { buildImageSrcset, collectHeadings } from './useMarkdown'

describe('collectHeadings', () => {
  it('提取 h2 / h3，并保留层级', () => {
    const headings = collectHeadings('# 标题\n\n## 第一节\n\n正文\n\n### 小节\n\n## 第二节')

    expect(headings).toEqual([
      { level: 2, text: '第一节', id: 'heading-0' },
      { level: 3, text: '小节', id: 'heading-1' },
      { level: 2, text: '第二节', id: 'heading-2' },
    ])
  })

  it('忽略 h1（文章标题由页面渲染）与 h4 以下（进目录太碎）', () => {
    const headings = collectHeadings('# 大标题\n\n#### 四级\n\n## 二级\n\n##### 五级')

    expect(headings.map((item) => item.text)).toEqual(['二级'])
  })

  it('id 用序号，中文标题也能得到稳定锚点', () => {
    const headings = collectHeadings('## 中文标题\n\n## 中文标题')

    // 同名标题也不会撞 id（序号递增），这正是用序号而非 slug 的原因
    expect(headings.map((item) => item.id)).toEqual(['heading-0', 'heading-1'])
  })

  it('跳过空标题', () => {
    expect(collectHeadings('## \n\n## 有内容')).toEqual([
      { level: 2, text: '有内容', id: 'heading-0' },
    ])
  })

  it('没有标题时返回空数组', () => {
    expect(collectHeadings('只有正文')).toEqual([])
    expect(collectHeadings('')).toEqual([])
    expect(collectHeadings(null)).toEqual([])
    expect(collectHeadings(undefined)).toEqual([])
  })

  it('标题里的行内标记被还原成纯文本', () => {
    const headings = collectHeadings('## **加粗**与`代码`')

    expect(headings[0].text).toBe('加粗与代码')
  })

  it('代码块里的 # 不会被当成标题', () => {
    const headings = collectHeadings('```\n## 这是代码里的井号\n```\n\n## 真标题')

    expect(headings.map((item) => item.text)).toEqual(['真标题'])
  })
})

describe('buildImageSrcset', () => {
  it('站内 WebP 图同时给出缩略图与原图两个候选', () => {
    expect(buildImageSrcset('/uploads/blog/2026/10/abc.webp')).toBe(
      '/uploads/blog/2026/10/abc_thumb.webp 400w, /uploads/blog/2026/10/abc.webp 1600w',
    )
  })

  it('外链图片不处理（拿不到对应的缩略图）', () => {
    expect(buildImageSrcset('https://cdn.example.com/a.webp')).toBeNull()
  })

  it('非 WebP 不处理（上传时没生成缩略图）', () => {
    expect(buildImageSrcset('/uploads/blog/2026/10/a.png')).toBeNull()
    expect(buildImageSrcset('/uploads/blog/2026/10/a.gif')).toBeNull()
  })
})
