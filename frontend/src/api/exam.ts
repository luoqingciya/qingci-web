/** 考试 API（规划书第十一章）。 */
import { http } from './client'
import type {
  Exam,
  ExamListQuery,
  ExamQuestion,
  ExamResult,
  ExamWritePayload,
  JudgeResult,
  ListQuery,
  Paged,
  Participant,
  QuestionWritePayload,
  StartExamResult,
  SubmissionDetail,
  SubmissionRow,
  SubmissionSummary,
  TakeInfo,
} from './types'

function toParams(query: object): Record<string, unknown> {
  return Object.fromEntries(
    Object.entries(query).filter(
      ([, value]) => value !== undefined && value !== null && value !== '',
    ),
  )
}

// ---------------- 后台 ----------------

export function fetchExams(query: ExamListQuery = {}): Promise<Paged<Exam>> {
  return http.get<Paged<Exam>>('/exam/exams', { params: toParams(query) })
}

export function fetchExam(id: number): Promise<Exam> {
  return http.get<Exam>(`/exam/exams/${id}`)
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

export function deleteExam(id: number): Promise<null> {
  return http.delete<null>(`/exam/exams/${id}`)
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
  )
}

export function deleteExamQuestion(
  examId: number,
  questionId: number,
): Promise<null> {
  return http.delete<null>(`/exam/exams/${examId}/questions/${questionId}`)
}

// ---------------- 名单（后台） ----------------

export function fetchParticipants(examId: number): Promise<Participant[]> {
  return http.get<Participant[]>(`/exam/exams/${examId}/participants`)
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
  )
}

export function deleteParticipant(examId: number, participantId: number): Promise<null> {
  return http.delete<null>(`/exam/exams/${examId}/participants/${participantId}`)
}

// ---------------- 成绩与评判（后台） ----------------

export function fetchSubmissions(examId: number): Promise<SubmissionRow[]> {
  return http.get<SubmissionRow[]>(`/exam/exams/${examId}/submissions`)
}

export function fetchPendingReviews(examId: number): Promise<SubmissionRow[]> {
  return http.get<SubmissionRow[]>(`/exam/exams/${examId}/review`)
}

export function fetchSubmissionDetail(
  submissionId: number,
): Promise<SubmissionDetail> {
  return http.get<SubmissionDetail>(`/exam/submissions/${submissionId}`)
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
    time_spent_sec?: number
  },
): Promise<{ saved: boolean; answered: number; deadline: string | null }> {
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

export function fetchExamResult(token: string, studentNo: string): Promise<ExamResult> {
  return http.get<ExamResult>(`/exam/take/${encodeURIComponent(token)}/result`, {
    params: { student_no: studentNo },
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
): Promise<JudgeResult> {
  return http.post<JudgeResult>(`/exam/take/${encodeURIComponent(token)}/check`, {
    question_id: questionId,
    user_answer: userAnswer,
  })
}

/** 题目模板下载地址（浏览器直接下载）。 */
export const QUESTION_TEMPLATE_JSON = '/api/exam/questions/template.json'
export const QUESTION_TEMPLATE_XLSX = '/api/exam/questions/template.xlsx'
export const PARTICIPANT_TEMPLATE_XLSX = '/api/exam/participants/template.xlsx'

export type { ListQuery }
