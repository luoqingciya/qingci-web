/** 考试 API（规划书第十一章）。 */
import { http } from './client'
import type {
  Exam,
  ExamListQuery,
  ExamQuestion,
  ExamWritePayload,
  JudgeResult,
  ListQuery,
  Paged,
  QuestionWritePayload,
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

export type { ListQuery }
