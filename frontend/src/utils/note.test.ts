import { describe, expect, it } from 'vitest'

import { countNoteChars, extractNotePreview, extractNoteTags, MAX_NOTE_TAGS } from './note'

describe('extractNotePreview', () => {
  it('handles empty or whitespace-only content', () => {
    expect(extractNotePreview('')).toEqual({ title: '无标题笔记', excerpt: '' })
    expect(extractNotePreview('   \n\n\t  ')).toEqual({ title: '无标题笔记', excerpt: '' })
  })

  it('strips markdown syntax for title and builds excerpt', () => {
    const md = [
      '# 周报总结 #工作',
      '',
      '> 本周完成了 **双栏工作台** 和 `自动保存`。',
      '- [x] 修复 [跳转链接](https://example.com) 的展示',
      '- 附图：![架构图](https://example.com/a.png)',
      '```ts',
      'const hidden = true',
      '```',
      '下一行补充说明',
    ].join('\n')

    expect(extractNotePreview(md)).toEqual({
      title: '周报总结 #工作',
      excerpt: '本周完成了 双栏工作台 和 自动保存。 修复 跳转链接 的展示 附图：[图片: 架构图] 下一行补充说明',
    })
  })

  it('truncates long excerpt to 140 chars with ellipsis', () => {
    const longLine = '字'.repeat(150)
    const result = extractNotePreview(`第一行标题\n${longLine}`)
    expect(result.title).toBe('第一行标题')
    expect(result.excerpt).toBe(`${'字'.repeat(140)}…`)
  })

  it('handles image without alt text and horizontal rules', () => {
    const md = '---\n![](https://example.com/pic.png)\n正文内容'
    expect(extractNotePreview(md)).toEqual({
      title: '[图片]',
      excerpt: '正文内容',
    })
  })
})

describe('extractNoteTags', () => {
  it('extracts deduplicated tags respecting punctuation boundaries', () => {
    const text = '记录 #前端 体验优化，#Vue3、#工作台! 再写一次 #前端 和 #a-b_c'
    expect(extractNoteTags(text)).toEqual(['前端', 'Vue3', '工作台', 'a-b_c'])
  })

  it('caps extracted tags at MAX_NOTE_TAGS (20)', () => {
    const text = Array.from({ length: 25 }, (_, i) => `#tag${i}`).join(' ')
    const tags = extractNoteTags(text)
    expect(tags).toHaveLength(MAX_NOTE_TAGS)
    expect(tags[0]).toBe('tag0')
    expect(tags[19]).toBe('tag19')
  })
})

describe('countNoteChars', () => {
  it('counts non-whitespace characters', () => {
    expect(countNoteChars('  hello \n 世界 \t 123 ')).toBe(10)
    expect(countNoteChars('')).toBe(0)
  })
})
