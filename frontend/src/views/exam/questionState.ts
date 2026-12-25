import type { ExamQuestion, JudgeResult, QuestionOption } from '../../api/types'

/** 与服务端 grading.rs 的客观题规则同步，避免判对但选项未高亮。 */
function normalizedJudge(input: string) {
  const value = input.toLowerCase().trim()
  if (['对', '正确', '是', 'true', 't', 'yes', 'y', '1', '√'].includes(value)) return '对'
  if (['错', '错误', '否', 'false', 'f', 'no', 'n', '0', '×', 'x'].includes(value)) return '错'
  return value
}

export function solutionKeys(type: number, answer?: string | null): Set<string> {
  const value = answer?.trim().toUpperCase()
  if (!value) return new Set()
  if (type === 3) return new Set([normalizedJudge(value)])
  if (type === 2) return new Set(value.match(/[A-Z]/g) ?? [])
  return new Set([value.match(/[A-Z]/)?.[0] ?? value])
}

export function optionKey(type: number, key: string): string {
  return type === 3 ? normalizedJudge(key) : key.trim().toUpperCase()
}

export function optionsFor(question: Pick<ExamQuestion, 'type' | 'options'>): QuestionOption[] {
  if (question.type === 3 && !question.options.length) {
    return [{ key: '对', text: '正确' }, { key: '错', text: '错误' }]
  }
  return question.options
}

export function questionStatus(
  id: number,
  answers: Record<number, string>,
  results?: Record<number, Pick<JudgeResult, 'correct'>>,
  failed?: Set<number>,
) {
  if (failed?.has(id)) return 'failed'
  const result = results?.[id]
  if (result) return result.correct === null ? 'manual' : result.correct ? 'correct' : 'wrong'
  if (!answers[id]?.trim()) return 'empty'
  return results ? 'draft' : 'answered'
}

export const statusLabel = {
  empty: '未答', draft: '待提交', manual: '待评判', correct: '正确',
  wrong: '错误', answered: '已答', failed: '保存失败',
}

export function nextInGroup(indices: number[], index: number): number | undefined {
  return indices.find(i => i > index) ?? indices.find(i => i !== index)
}
