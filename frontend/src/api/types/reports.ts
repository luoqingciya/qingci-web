import type { MonitorSnapshotRef } from './proctor'

export interface ScoreBand {
  label: string
  low: number
  high: number
  count: number
}

export interface ExamStatsSummary {
  participant_count: number
  submitted_count: number
  /** 待评判答卷数；> 0 时统计为暂定值 */
  pending_review_count: number
  participation_rate: number | null
  max_score: number
  pass_score: number
  pass_rate: number | null
  passed_count: number
  avg_score: number | null
  median_score: number | null
  std_score: number | null
  highest_score: number | null
  lowest_score: number | null
  score_distribution: ScoreBand[]
}

export interface ExamQuestionStat {
  question_id: number
  order_no: number
  type: number
  score: number
  knowledge_tags: string[]
  answered_count: number
  correct_count: number
  correct_rate: number | null
  avg_score: number | null
  avg_score_rate: number | null
  /** 区分度 = 高分组得分率 − 低分组得分率（各取 27%） */
  discrimination: number | null
}

export interface KnowledgeStat {
  tag: string
  question_count: number
  answered_count: number
  max_score: number
  earned: number
  mastery: number | null
}

export interface SharedIdentityGroups {
  ip_groups: { ip: string; student_nos: string[]; count: number }[]
  fingerprint_groups: { fingerprint: string; student_nos: string[]; count: number }[]
  /** 同一 IP **且**同一指纹下出现多个学号：同一台设备换学号登录 */
  strong_groups: { ip: string; fingerprint: string; student_nos: string[]; count: number }[]
  flagged_student_nos: string[]
}

export interface ExamStatistics {
  exam: {
    id: number
    title: string
    mode: number
    status: number
    pass_score: number | null
  }
  summary: ExamStatsSummary
  questions: ExamQuestionStat[]
  knowledge: KnowledgeStat[]
  shared_identities: SharedIdentityGroups
}

export interface StudentReportAnswer {
  question_id: number
  order_no: number
  type: number
  type_label: string
  stem: string
  score: number
  knowledge_tags: string[]
  answered: boolean
  earned: number
  time_spent_sec: number | null
  user_answer: string | null
  reference_answer: string | null
  needs_manual_review: boolean
  reviewer_comment: string | null
}

export interface StudentReportProctor {
  tab_hidden_count: number
  window_blur_count: number
  anomaly_count: number
  snapshot_count: number
  latest_snapshot: MonitorSnapshotRef | null
}

export interface StudentReport {
  exam: { id: number; title: string; mode: number; participant_count: number }
  submission_id: number
  participant_id: number
  student_no: string
  name: string
  status: number
  total_score: number
  max_score: number
  rank: number
  total_students: number
  percentile: number | null
  submitted_at: string | null
  time_spent_sec: number
  answers: StudentReportAnswer[]
  knowledge: { tag: string; max_score: number; earned: number; mastery: number | null }[]
  proctor: StudentReportProctor
}
