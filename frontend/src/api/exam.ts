/** 考试 API（规划书第十一章）。 */
import { API_BASE, http, LONG_TIMEOUT_MS, toParams } from './client'
import type { ListQuery, Paged } from './types/common'
import type {
  Exam,
  ExamListQuery,
  ExamQuestion,
  ExamWritePayload,
  JudgeResult,
  PurgePreview,
  QuestionWritePayload,
  TakeInfo,
  WrongBookData,
  WrongReviewResult,
  WrongSolution,
} from './types/exam'
import type {
  ExamResult,
  Participant,
  StartExamResult,
  SubmissionDetail,
  SubmissionRow,
  SubmissionSummary,
} from './types/submissions'
import type {
  ClientInfoPayload,
  MonitorOverview,
  ProctorEventPayload,
  SubmissionSnapshot,
} from './types/proctor'
import type { ExamStatistics, StudentReport } from './types/reports'

// ---------------- 后台 ----------------

export function fetchExams(query: ExamListQuery = {}): Promise<Paged<Exam>> {
  return http.get<Paged<Exam>>('/exam/exams', { params: toParams(query) })
}

export function fetchExam(id: number, signal?: AbortSignal): Promise<Exam> {
  return http.get<Exam>(`/exam/exams/${id}`, { signal })
}

export function createExam(payload: ExamWritePayload): Promise<Exam> {
  return http.post<Exam>('/exam/exams', payload)
}

export function updateExam(id: number, payload: ExamWritePayload): Promise<Exam> {
  return http.patch<Exam>(`/exam/exams/${id}`, payload)
}

export function setExamArchived(id: number, archived: boolean): Promise<Exam> {
  return http.post<Exam>(`/exam/exams/${id}/archive`, { archived })
}

export function restoreExam(id: number): Promise<Exam> {
  return http.post<Exam>(`/exam/exams/${id}/restore`)
}

/** 重新生成考生入口 token：旧链接立即失效，调用方必须先经确认框。 */
export function regenerateExamToken(id: number): Promise<{ token: string }> {
  return http.post<{ token: string }>(`/exam/exams/${id}/token/regenerate`)
}

export function deleteExam(id: number, confirm = false): Promise<{ deleted: boolean; pending_reviews: number }> {
  return http.delete(`/exam/exams/${id}${confirm ? '?confirm=true' : ''}`)
}

/** 彻底删除前的「将删除什么」预览（不可逆操作要让用户看到代价）。 */
export function fetchPurgePreview(id: number): Promise<PurgePreview> {
  return http.get<PurgePreview>(`/exam/exams/${id}/purge-preview`)
}

/** 彻底删除：必须逐字输入考试标题（后端会校验）。 */
export function purgeExam(id: number, title: string): Promise<PurgePreview & { purged: boolean; removed_files: number }> {
  return http.post(`/exam/exams/${id}/purge`, { title })
}

// ---------------- 题目 ----------------

export function fetchExamQuestions(examId: number): Promise<ExamQuestion[]> {
  return http.get<ExamQuestion[]>(`/exam/exams/${examId}/questions`)
}

export function importQuestions(
  examId: number,
  questions: QuestionWritePayload[],
  replace = false,
): Promise<{ imported: number; total: number }> {
  return http.post(`/exam/exams/${examId}/import/questions`, { questions, replace })
}

export function importQuestionsFile(
  examId: number,
  file: File,
  replace = false,
): Promise<{ imported: number; total: number }> {
  const form = new FormData()
  form.append('file', file)
  return http.post(
    `/exam/exams/${examId}/import/questions/file?replace=${replace ? 'true' : 'false'}`,
    form,
    { timeout: LONG_TIMEOUT_MS },
  )
}

export function deleteExamQuestion(
  examId: number,
  questionId: number,
): Promise<null> {
  return http.delete<null>(`/exam/exams/${examId}/questions/${questionId}`)
}

/** 后台在线新增单题（不必重传整份 Excel）。 */
export function createExamQuestion(
  examId: number,
  payload: QuestionWritePayload,
): Promise<ExamQuestion> {
  return http.post<ExamQuestion>(`/exam/exams/${examId}/questions`, payload)
}

/**
 * 编辑单题。
 *
 * 已有答卷时后端会拒绝修改答案与分值（历史成绩不会重算），
 * 界面上要据此给出提示，而不是让用户以为保存成功了。
 */
export function updateExamQuestion(
  examId: number,
  questionId: number,
  payload: QuestionWritePayload,
): Promise<ExamQuestion> {
  return http.put<ExamQuestion>(`/exam/exams/${examId}/questions/${questionId}`, payload)
}

// ---------------- 名单（后台） ----------------

export function fetchParticipants(
  examId: number,
  query: ListQuery = {},
): Promise<Paged<Participant>> {
  return http.get<Paged<Participant>>(`/exam/exams/${examId}/participants`, {
    params: toParams(query),
  })
}

export function importParticipantsFile(
  examId: number,
  file: File,
  replace = false,
): Promise<{ imported: number; skipped: number; total: number }> {
  const form = new FormData()
  form.append('file', file)
  return http.post(
    `/exam/exams/${examId}/import/participants?replace=${replace ? 'true' : 'false'}`,
    form,
    { timeout: LONG_TIMEOUT_MS },
  )
}

export function deleteParticipant(examId: number, participantId: number): Promise<null> {
  return http.delete<null>(`/exam/exams/${examId}/participants/${participantId}`)
}

// ---------------- 成绩与评判（后台） ----------------

export function fetchSubmissions(
  examId: number,
  query: ListQuery = {},
): Promise<Paged<SubmissionRow>> {
  return http.get<Paged<SubmissionRow>>(`/exam/exams/${examId}/submissions`, {
    params: toParams(query),
  })
}

export function fetchPendingReviews(
  examId: number,
  query: ListQuery = {},
): Promise<Paged<SubmissionRow>> {
  return http.get<Paged<SubmissionRow>>(`/exam/exams/${examId}/review`, {
    params: toParams(query),
  })
}

/**
 * 批量结算「已超时但仍显示进行中」的答卷。
 *
 * 超时自动提交是惰性的——只在考生下次交互时触发；考生关掉页面后答卷会一直停在
 * 「进行中」。这个接口让管理端按需收尾，不必等考生再进来。
 */
export function settleExpiredSubmissions(
  examId: number,
): Promise<{ settled: number; skipped: number }> {
  return http.post<{ settled: number; skipped: number }>(
    `/exam/exams/${examId}/settle-expired`,
    {},
  )
}

export function fetchSubmissionDetail(
  submissionId: number,
): Promise<SubmissionDetail> {
  return http.get<SubmissionDetail>(`/exam/submissions/${submissionId}`)
}

export function resetSubmissionSession(submissionId: number): Promise<null> {
  return http.post<null>(`/exam/submissions/${submissionId}/reset-session`, {})
}

export function scoreAnswer(
  answerId: number,
  score: number,
  comment: string | null,
): Promise<SubmissionSummary> {
  return http.post<SubmissionSummary>(`/exam/answers/${answerId}/score`, {
    score,
    comment,
  })
}

// ---------------- 考试模式（公开） ----------------

export function startExam(
  token: string,
  payload: { name: string; student_no: string; consent: boolean },
): Promise<StartExamResult> {
  return http.post<StartExamResult>(`/exam/take/${encodeURIComponent(token)}/start`, payload)
}

export function saveExamAnswer(
  token: string,
  payload: {
    submission_token: string
    question_id: number
    user_answer: string
    revision: number
    time_spent_sec?: number
  },
): Promise<{ saved: boolean; revision: number; answered: number; deadline: string | null }> {
  return http.post(`/exam/take/${encodeURIComponent(token)}/save`, payload)
}

export function submitExam(
  token: string,
  submissionToken: string,
): Promise<SubmissionSummary> {
  return http.post<SubmissionSummary>(`/exam/take/${encodeURIComponent(token)}/submit`, {
    submission_token: submissionToken,
  })
}

export function fetchExamResult(
  token: string,
  studentNo: string,
  name: string,
): Promise<ExamResult> {
  return http.get<ExamResult>(`/exam/take/${encodeURIComponent(token)}/result`, {
    params: { student_no: studentNo, name },
  })
}

// ---------------- 刷题（公开） ----------------

export function fetchTakeInfo(token: string): Promise<TakeInfo> {
  return http.get<TakeInfo>(`/exam/take/${encodeURIComponent(token)}`)
}

export function fetchTakeQuestions(token: string): Promise<ExamQuestion[]> {
  return http.get<ExamQuestion[]>(`/exam/take/${encodeURIComponent(token)}/questions`)
}

export function checkAnswer(
  token: string,
  questionId: number,
  userAnswer: string,
  learnerKey?: string,
): Promise<JudgeResult> {
  return http.post<JudgeResult>(`/exam/take/${encodeURIComponent(token)}/check`, {
    question_id: questionId,
    user_answer: userAnswer,
    learner_key: learnerKey ?? null,
  })
}

// ---------------- 错题本（learner_key 归属，跨考试聚合） ----------------

export function fetchWrongBook(learnerKey: string): Promise<WrongBookData> {
  return http.get<WrongBookData>('/exam/wrongbook', {
    params: { learner_key: learnerKey },
  })
}

export function submitWrongReview(payload: {
  learnerKey: string
  questionId: number
  userAnswer?: string
  passed?: boolean
}): Promise<WrongReviewResult> {
  return http.post<WrongReviewResult>('/exam/wrongbook/review', {
    learner_key: payload.learnerKey,
    question_id: payload.questionId,
    user_answer: payload.userAnswer ?? null,
    passed: payload.passed ?? null,
  })
}

export function removeWrongBookEntry(questionId: number, learnerKey: string): Promise<null> {
  return http.delete(`/exam/wrongbook/${questionId}`, {
    params: { learner_key: learnerKey },
  })
}

/** 查看错题解析（只读，不推进复习阶段）。主观题「先看解析再自评」用。 */
export function fetchWrongSolution(
  questionId: number,
  learnerKey: string,
): Promise<WrongSolution> {
  return http.get<WrongSolution>(`/exam/wrongbook/${questionId}/solution`, {
    params: { learner_key: learnerKey },
  })
}

/** 题目模板下载地址（浏览器直接下载）。 */
export const QUESTION_TEMPLATE_JSON = `${API_BASE}/exam/questions/template.json`
export const QUESTION_TEMPLATE_XLSX = `${API_BASE}/exam/questions/template.xlsx`
export const PARTICIPANT_TEMPLATE_XLSX = `${API_BASE}/exam/participants/template.xlsx`

// ---------------- 防作弊监控（规划书 11.5 / 11.6） ----------------

/** 上报环境信息（考生端，凭 token + 答卷凭证）。 */
export function reportClientInfo(
  token: string,
  payload: ClientInfoPayload,
): Promise<{ recorded: boolean; submission_id: number; ip: string | null }> {
  return http.post(`/exam/take/${encodeURIComponent(token)}/client-info`, payload)
}

/**
 * 批量上报监考事件。
 *
 * 走普通 POST 而不是 `sendBeacon`：axios 能拿到失败原因，便于在控制台排查。
 * 只有**页面正在被切走**的场景才用 `sendBeacon`（见 `useProctor`），
 * 因为那种时刻普通 fetch 会被浏览器取消。
 */
export function reportProctorEvents(
  token: string,
  submissionToken: string,
  events: ProctorEventPayload[],
): Promise<{ accepted: number; server_at: string | null }> {
  return http.post(`/exam/take/${encodeURIComponent(token)}/events`, {
    submission_token: submissionToken,
    events,
  })
}

/** 上报抓拍图片。 */
export function uploadProctorSnapshot(
  token: string,
  submissionToken: string,
  blob: Blob,
  reason: 'first' | 'interval' | 'tab_hidden' = 'interval',
): Promise<{
  id: number
  url: string
  size: number | null
  captured_at: string | null
  used: number
  limit: number
}> {
  const form = new FormData()
  form.append('submission_token', submissionToken)
  form.append('reason', reason)
  form.append('file', blob, 'snapshot.jpg')
  return http.post(`/exam/take/${encodeURIComponent(token)}/snapshot`, form)
}

/** 监控面板聚合数据（后台，10 秒轮询）。 */
export function fetchMonitorOverview(examId: number, signal?: AbortSignal): Promise<MonitorOverview> {
  return http.get<MonitorOverview>(`/exam/exams/${examId}/monitor`, { signal })
}

/** 某份答卷的抓拍列表（后台）。 */
export function fetchSubmissionSnapshots(
  submissionId: number, signal?: AbortSignal,
): Promise<{ submission_id: number; items: SubmissionSnapshot[] }> {
  return http.get(`/exam/submissions/${submissionId}/snapshots`, { signal })
}

/** 抓拍图片的鉴权访问地址（`<img src>` 直接用，Cookie 由浏览器自动带上）。 */
export function snapshotFileUrl(snapshotId: number): string {
  return `${API_BASE}/exam/proctor/snapshots/${snapshotId}/file`
}

// ---------------- 统计分析（规划书 11.7） ----------------

/** 单场考试统计分析（实时计算，同时刷新快照表）。 */
export function fetchExamStats(examId: number): Promise<ExamStatistics> {
  return http.get<ExamStatistics>(`/exam/exams/${examId}/stats`)
}

/** 单考生成绩报告（排名、百分位、逐题明细、知识点雷达、监考数据）。 */
export function fetchStudentReport(
  examId: number,
  submissionId: number,
): Promise<StudentReport> {
  return http.get<StudentReport>(`/exam/exams/${examId}/report/${submissionId}`)
}

export type { ListQuery }
