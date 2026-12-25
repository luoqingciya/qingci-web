import { describe, expect, it } from 'vitest'
import { nextInGroup, optionKey, optionsFor, questionStatus, solutionKeys } from './questionState'

describe('题卡与作答反馈', () => {
  it('多选兼容紧凑、乱序、重复字母及中英文分隔符', () => {
    for (const answer of ['ac', 'A, C', 'c， a  A']) {
      expect(solutionKeys(2, answer)).toEqual(new Set(['A', 'C']))
    }
    expect(solutionKeys(1, ' a. 主键 ')).toEqual(new Set(['A']))
    expect(solutionKeys(1, null).size).toBe(0)
  })

  it('判断题区分正确、错误别名，空选项时提供默认选项', () => {
    expect(optionsFor({ type: 3, options: [] }).map(o => o.key)).toEqual(['对', '错'])
    for (const truth of ['是', ' TRUE ', '√', '1', '正确']) {
      expect(solutionKeys(3, truth).has(optionKey(3, '对'))).toBe(true)
    }
    for (const falsehood of ['错', '否', 'FALSE', '×', '0']) {
      expect(solutionKeys(3, falsehood).has(optionKey(3, '错误'))).toBe(true)
    }
    expect(optionsFor({ type: 6, options: [] })).toEqual([])
  })

  it('练习草稿和待评判不能计为错题，正式考试显示同步失败', () => {
    const answers = { 1: 'A', 2: '  ' }
    expect(questionStatus(1, answers, {})).toBe('draft')
    expect(questionStatus(1, answers)).toBe('answered')
    expect(questionStatus(2, answers)).toBe('empty')
    expect(questionStatus(1, answers, { 1: { correct: null } })).toBe('manual')
    expect(questionStatus(1, answers, { 1: { correct: false } })).toBe('wrong')
    expect(questionStatus(1, answers, { 1: { correct: true } })).toBe('correct')
    expect(questionStatus(2, answers, undefined, new Set([2]))).toBe('failed')
  })

  it('跳到下一道符合条件的题，到末尾时回绕并跳过当前题', () => {
    expect(nextInGroup([1, 4, 7], 4)).toBe(7)
    expect(nextInGroup([1, 4, 7], 7)).toBe(1)
    expect(nextInGroup([0], 4)).toBe(0)
    expect(nextInGroup([3], 3)).toBeUndefined()
    expect(nextInGroup([], 2)).toBeUndefined()
  })
})
