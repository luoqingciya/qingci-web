import type { ListQuery } from './common'

/** 考试模式，与规划书 5.6 的数值语义一致。 */
export const EXAM_MODE = {
  PRACTICE: 1,
  EXAM: 2,
} as const

/** 考试状态：0 未发布 / 1 进行中 / 2 已结束。 */
export const EXAM_STATUS = {
  UNPUBLISHED: 0,
  RUNNING: 1,
  FINISHED: 2,
} as const

/** 题型：1 单选 2 多选 3 判断 4 填空 5 代码 6 简答。 */
export const QUESTION_TYPE_LABELS: Record<number, string> = {
  1: '单选',
  2: '多选',
  3: '判断',
  4: '填空',
  5: '代码',
  6: '简答',
}

export interface Exam {
  id: number
  title: string
  token: string
  mode: number
  duration_min: number | null
  start_at: string | null
  end_at: string | null
  status: number
  /** 及格线；为 null 时后端按满分 60% 计算（规划书 11.7） */
  pass_score: number | null
  archived: boolean
  archived_at: string | null
  deleted_at: string | null
  created_at: string | null
  question_count?: number
}

export interface ExamWritePayload {
  title?: string
  token?: string | null
  mode?: number
  duration_min?: number | null
  start_at?: string | null
  end_at?: string | null
  status?: number
  pass_score?: number | null
}

/** 彻底删除前的数据量预览（规划书 11.9）。 */
export interface PurgePreview {
  title: string
  participants: number
  submissions: number
  answers: number
  questions: number
  proctor_events: number
  proctor_snapshots: number
  snapshot_files: number
}

export interface QuestionOption {
  key: string
  text: string
}

export interface ExamQuestion {
  id: number
  order_no: number
  type: number
  type_label: string
  stem: string
  options: QuestionOption[]
  score: number
  knowledge_tags: string[]
  /** 仅后台视图包含 */
  answer?: string | null
  analysis?: string | null
}

export interface QuestionWritePayload {
  type: number
  stem: string
  options?: QuestionOption[]
  answer?: string | null
  analysis?: string | null
  knowledge_tags?: string[]
  score?: number
  order_no?: number
}

export interface TakeInfo {
  title: string
  token: string
  mode: number
  mode_label: string
  status: number
  duration_min: number | null
  question_count: number
  total_score: number
  /** 考试已结束：仍允许查分，但不再显示开考表单 */
  ended: boolean
}

export interface JudgeResult {
  question_id: number
  type: number
  auto_scored: boolean
  correct: boolean | null
  score: number
  needs_manual_review: boolean
  answer: string | null
  analysis: string | null
  /** 判题带 learner_key 时返回：错题本登记 / 阶段推进结果 */
  wrongbook?: WrongBookState | null
}

export interface ExamListQuery extends ListQuery {
  group?: 'default' | 'archived' | 'trash'
}

/** 判题 / 复习后的错题本状态块。 */
export interface WrongBookState {
  recorded: boolean
  stage: number | null
  wrong_count: number
  next_review_at: string | null
  mastered: boolean
}

/** 错题本条目：题目数据来自服务端（考试删除时条目随之 CASCADE）。 */
export interface WrongBookItem {
  question_id: number
  exam_id: number
  exam_title: string
  type: number
  type_label: string
  stem: string
  options: QuestionOption[]
  score: number
  wrong_count: number
  stage: number
  next_review_at: string | null
  last_wrong_at: string
}

export interface WrongBookCounts {
  due: number
  upcoming: number
  mastered: number
}

export interface WrongBookData {
  counts: WrongBookCounts
  due: WrongBookItem[]
  upcoming: WrongBookItem[]
  mastered: WrongBookItem[]
}

/** 错题解析：只读，不推进复习阶段（用于「先看解析再自评」）。 */
export interface WrongSolution {
  question_id: number
  type: number
  answer: string | null
  analysis: string | null
}

/** 复习作答结果：判卷信息 + 错题本状态推进。 */
export interface WrongReviewResult extends WrongBookState {
  question_id: number
  correct: boolean
  needs_manual_review: boolean
  answer: string | null
  analysis: string | null
}
