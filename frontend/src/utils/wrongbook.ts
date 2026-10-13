/**
 * 错题本（浏览器本地存储）。
 *
 * **为什么存在浏览器里**：刷题模式是**无身份**的（不需要登录，也没有学号），
 * 错题没法绑定到人。放服务端只能拿「考生自己填的学号」当 key——既可伪造，
 * 又等于把「某人做错了哪些题」长期留在服务器上。本地存储避开了这两件事，
 * 代价是换设备 / 清缓存就没了（已在使用说明里写明）。
 *
 * 存的是**题目快照**而不是题号：考试可能被删、题目可能被改，只存 id 的话
 * 错题本会指向不存在的内容。快照让错题本自包含，也顺带避免了回头再请求答案
 * （答案本来就不该在列表接口下发）。
 *
 * 所有函数都把 storage 作为可注入参数（默认 `localStorage`），这样在 Node 里
 * 也能直接单测，不必引入 DOM 环境。
 */
import type { ExamQuestion, JudgeResult } from '../api/types'

/** 错题条目：题干与答案都是**快照**，不依赖服务端是否还留着那场考试。 */
export interface WrongQuestion {
  /** 去重键：同一场考试的同一道题只保留最近一次 */
  key: string
  token: string
  examTitle: string
  questionId: number
  type: number
  typeLabel: string
  stem: string
  options: { key: string; text: string }[]
  userAnswer: string | null
  correctAnswer: string | null
  analysis: string | null
  /** 收录时间（ISO 字符串） */
  wrongAt: string
}

/** 本地存储键。带前缀避免与站点其它数据冲突。 */
export const WRONG_BOOK_KEY = 'qingci:wrongbook'

/**
 * 条目上限。超出后丢弃**最早**的——错题本的意义在于近期复习，
 * 攒到几百条反而没人看，也会把 localStorage 撑爆（配额通常 5MB）。
 */
export const MAX_WRONG_QUESTIONS = 200

/** 允许注入的存储接口（`localStorage` 在隐私模式下可能抛异常）。 */
export interface WrongBookStorage {
  getItem(key: string): string | null
  setItem(key: string, value: string): void
}

export function wrongKey(token: string, questionId: number): string {
  return `${token}#${questionId}`
}

/** 取全部错题，最新的在前。数据损坏时返回空列表而不是抛错。 */
export function loadWrongQuestions(
  storage: WrongBookStorage | null = typeof localStorage === 'undefined' ? null : localStorage,
): WrongQuestion[] {
  if (!storage) return []
  try {
    const raw = storage.getItem(WRONG_BOOK_KEY)
    if (!raw) return []
    const parsed: unknown = JSON.parse(raw)
    if (!Array.isArray(parsed)) return []
    // 逐条校验：旧版本写下的数据可能缺字段，宁可少一条也不要让页面崩掉
    return parsed.filter(
      (item): item is WrongQuestion =>
        typeof item === 'object' &&
        item !== null &&
        typeof (item as WrongQuestion).key === 'string' &&
        typeof (item as WrongQuestion).stem === 'string',
    )
  } catch {
    return []
  }
}

/** 覆盖写入；写失败（配额满 / 隐私模式）时静默忽略，不影响答题。 */
export function saveWrongQuestions(
  items: WrongQuestion[],
  storage: WrongBookStorage | null = typeof localStorage === 'undefined' ? null : localStorage,
): void {
  if (!storage) return
  try {
    storage.setItem(WRONG_BOOK_KEY, JSON.stringify(items.slice(0, MAX_WRONG_QUESTIONS)))
  } catch {
    // 存不下就算了——错题本不该成为答题的阻碍
  }
}

/**
 * 收录一道错题。
 *
 * 同一道题重复答错只保留**最新**一次（连同新的错答），并移到列表最前；
 * 列表满了就丢掉最早的一条。
 */
export function addWrongQuestion(
  item: WrongQuestion,
  storage: WrongBookStorage | null = typeof localStorage === 'undefined' ? null : localStorage,
): WrongQuestion[] {
  const rest = loadWrongQuestions(storage).filter((existing) => existing.key !== item.key)
  const next = [item, ...rest].slice(0, MAX_WRONG_QUESTIONS)
  saveWrongQuestions(next, storage)
  return next
}

export function removeWrongQuestion(
  key: string,
  storage: WrongBookStorage | null = typeof localStorage === 'undefined' ? null : localStorage,
): WrongQuestion[] {
  const next = loadWrongQuestions(storage).filter((item) => item.key !== key)
  saveWrongQuestions(next, storage)
  return next
}

export function clearWrongQuestions(
  storage: WrongBookStorage | null = typeof localStorage === 'undefined' ? null : localStorage,
): void {
  if (!storage) return
  try {
    storage.setItem(WRONG_BOOK_KEY, '[]')
  } catch {
    /* 同上 */
  }
}

/**
 * 由「题目 + 判题结果」组装一条错题。
 *
 * 只有**判定为错**（`correct === false`）时才该调用：`correct === null` 表示
 * 转人工（填空 / 代码 / 简答），那不算错，收进错题本会误导复习。
 */
export function buildWrongQuestion(
  question: ExamQuestion,
  result: JudgeResult,
  context: { token: string; examTitle: string; userAnswer: string | null; wrongAt: string },
): WrongQuestion {
  return {
    key: wrongKey(context.token, question.id),
    token: context.token,
    examTitle: context.examTitle,
    questionId: question.id,
    type: question.type,
    typeLabel: question.type_label,
    stem: question.stem,
    options: question.options.map((option) => ({ key: option.key, text: option.text })),
    userAnswer: context.userAnswer,
    correctAnswer: result.answer ?? null,
    analysis: result.analysis ?? null,
    wrongAt: context.wrongAt,
  }
}
