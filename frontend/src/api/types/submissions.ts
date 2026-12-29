import type { ExamQuestion } from './exam'

/** 答卷状态：0 进行中 / 1 待评判 / 2 已完成。 */
export const SUBMISSION_STATUS = {
  IN_PROGRESS: 0,
  PENDING_REVIEW: 1,
  COMPLETED: 2,
} as const

export interface Participant {
  id: number
  name: string
  student_no: string
  has_submission: boolean
  submission_status: number | null
}

export interface StartExamResult {
  submission_token: string
  submission_id: number
  started_at: string | null
  deadline: string | null
  /** 服务端当前时间：前端用它算时钟偏移，避免考生设备时钟不准导致误判超时 */
  server_now: string | null
  duration_min: number | null
  name: string
  student_no: string
  questions: ExamQuestion[]
  saved_answers: Record<string, string>
  saved_revisions: Record<string, number>
  /** 断线重连回填：每题已累计的答题秒数（覆盖写，必须先回填再累加） */
  saved_times: Record<string, number>
}

export interface SubmissionSummary {
  submission_id: number
  status: number
  status_label: string
  total_score: number
  started_at: string | null
  submitted_at: string | null
}

export interface SubmissionRow extends SubmissionSummary {
  participant_id: number
  name: string
  student_no: string
  max_score: number
  pending_review_count: number
}

export interface SubmissionAnswer {
  id: number
  question_id: number
  order_no: number
  type: number
  type_label: string
  stem: string
  max_question_score: number
  user_answer: string | null
  score: number
  auto_scored: boolean
  needs_manual_review: boolean
  reviewer_comment: string | null
  time_spent_sec: number | null
  /** 仅后台答卷详情包含 */
  reference_answer?: string | null
}

export interface SubmissionDetail extends SubmissionSummary {
  exam_id: number
  name: string
  student_no: string
  answers: SubmissionAnswer[]
}

export interface ExamResultAnswer {
  question_id: number
  order_no: number
  type: number
  type_label: string
  stem: string
  max_question_score: number
  score: number
  answered: boolean
  needs_manual_review: boolean
  reviewer_comment: string | null
}

export interface ExamResult extends SubmissionSummary {
  title: string
  name: string
  student_no: string
  max_score: number
  answers: ExamResultAnswer[]
}
