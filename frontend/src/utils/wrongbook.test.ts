import { describe, expect, it } from 'vitest'

import type { ExamQuestion, JudgeResult } from '../api/types'
import {
  MAX_WRONG_QUESTIONS,
  WRONG_BOOK_KEY,
  addWrongQuestion,
  buildWrongQuestion,
  clearWrongQuestions,
  loadWrongQuestions,
  removeWrongQuestion,
  type WrongBookStorage,
  type WrongQuestion,
  wrongKey,
} from './wrongbook'

/** 内存版存储：避免引入 DOM 环境，也便于断言写入内容。 */
function memoryStorage(initial: Record<string, string> = {}): WrongBookStorage & {
  data: Record<string, string>
} {
  const data = { ...initial }
  return {
    data,
    getItem: (key) => data[key] ?? null,
    setItem: (key, value) => {
      data[key] = value
    },
  }
}

function wrong(overrides: Partial<WrongQuestion> = {}): WrongQuestion {
  return {
    key: 'tok#1',
    token: 'tok',
    examTitle: 'Python 基础练习',
    questionId: 1,
    type: 1,
    typeLabel: '单选',
    stem: '1 + 1 = ?',
    options: [
      { key: 'A', text: '1' },
      { key: 'B', text: '2' },
    ],
    userAnswer: 'A',
    correctAnswer: 'B',
    analysis: '显然',
    wrongAt: '2026-10-13T12:00:00.000Z',
    ...overrides,
  }
}

describe('wrongKey', () => {
  it('同一场考试同一题得到同一个键', () => {
    expect(wrongKey('tok', 7)).toBe('tok#7')
    expect(wrongKey('tok', 7)).toBe(wrongKey('tok', 7))
  })

  it('不同考试或不同题目的键不同', () => {
    expect(wrongKey('tok', 7)).not.toBe(wrongKey('other', 7))
    expect(wrongKey('tok', 7)).not.toBe(wrongKey('tok', 8))
  })
})

describe('loadWrongQuestions', () => {
  it('没有数据时返回空列表', () => {
    expect(loadWrongQuestions(memoryStorage())).toEqual([])
  })

  it('数据损坏时返回空列表而不是抛错', () => {
    expect(loadWrongQuestions(memoryStorage({ [WRONG_BOOK_KEY]: '{不是 JSON' }))).toEqual([])
    expect(loadWrongQuestions(memoryStorage({ [WRONG_BOOK_KEY]: '{"a":1}' }))).toEqual([])
  })

  it('过滤掉缺字段的脏数据', () => {
    const raw = JSON.stringify([wrong(), { key: 'x' }, null, wrong({ key: 'tok#2' })])
    expect(loadWrongQuestions(memoryStorage({ [WRONG_BOOK_KEY]: raw }))).toHaveLength(2)
  })

  it('storage 不可用时返回空列表', () => {
    expect(loadWrongQuestions(null)).toEqual([])
  })
})

describe('addWrongQuestion', () => {
  it('新错题放在最前面', () => {
    const storage = memoryStorage()
    addWrongQuestion(wrong({ key: 'tok#1' }), storage)
    const list = addWrongQuestion(wrong({ key: 'tok#2' }), storage)

    expect(list.map((item) => item.key)).toEqual(['tok#2', 'tok#1'])
  })

  it('同一道题重复答错只保留最新一次', () => {
    const storage = memoryStorage()
    addWrongQuestion(wrong({ key: 'tok#1', userAnswer: 'A' }), storage)
    const list = addWrongQuestion(wrong({ key: 'tok#1', userAnswer: 'C' }), storage)

    expect(list).toHaveLength(1)
    expect(list[0].userAnswer).toBe('C')
  })

  it('超过上限时丢弃最早的一条', () => {
    const storage = memoryStorage()
    for (let i = 0; i < MAX_WRONG_QUESTIONS + 5; i++) {
      addWrongQuestion(wrong({ key: `tok#${i}` }), storage)
    }
    const list = loadWrongQuestions(storage)

    expect(list).toHaveLength(MAX_WRONG_QUESTIONS)
    // 最新的那条在，最早的几条已经被挤掉
    expect(list[0].key).toBe(`tok#${MAX_WRONG_QUESTIONS + 4}`)
    expect(list.some((item) => item.key === 'tok#0')).toBe(false)
  })

  it('写失败（配额满）时不抛错', () => {
    const storage: WrongBookStorage = {
      getItem: () => null,
      setItem: () => {
        throw new Error('QuotaExceededError')
      },
    }
    expect(() => addWrongQuestion(wrong(), storage)).not.toThrow()
  })
})

describe('removeWrongQuestion / clearWrongQuestions', () => {
  it('按 key 移除单条', () => {
    const storage = memoryStorage()
    addWrongQuestion(wrong({ key: 'tok#1' }), storage)
    addWrongQuestion(wrong({ key: 'tok#2' }), storage)

    const list = removeWrongQuestion('tok#1', storage)

    expect(list.map((item) => item.key)).toEqual(['tok#2'])
  })

  it('清空后为空', () => {
    const storage = memoryStorage()
    addWrongQuestion(wrong(), storage)

    clearWrongQuestions(storage)

    expect(loadWrongQuestions(storage)).toEqual([])
  })
})

describe('buildWrongQuestion', () => {
  it('把题目与判题结果组装成自包含的快照', () => {
    const question = {
      id: 9,
      type: 1,
      type_label: '单选',
      stem: '题干',
      options: [{ key: 'A', text: '选项甲' }],
    } as ExamQuestion
    const result = { answer: 'B', analysis: '解析文字' } as JudgeResult

    const item = buildWrongQuestion(question, result, {
      token: 'tok',
      examTitle: '练习',
      userAnswer: 'A',
      wrongAt: '2026-10-13T12:00:00.000Z',
    })

    expect(item.key).toBe('tok#9')
    expect(item.correctAnswer).toBe('B')
    expect(item.analysis).toBe('解析文字')
    expect(item.options).toEqual([{ key: 'A', text: '选项甲' }])
  })

  it('判题结果没给答案时落成 null，不写 undefined', () => {
    const item = buildWrongQuestion({ id: 1, options: [] } as unknown as ExamQuestion, {} as JudgeResult, {
      token: 'tok',
      examTitle: '练习',
      userAnswer: 'A',
      wrongAt: 'now',
    })

    expect(item.correctAnswer).toBeNull()
    expect(item.analysis).toBeNull()
  })
})
