import { computed, type Ref } from 'vue'
import type { RuntimeLogsResult } from '../../api/ops'
import { parseAccess } from '../../utils/accessLog'

const levels = [['','全部'],['ERROR','错误'],['WARNING','警告'],['INFO','信息'],['DEBUG','调试'],['OTHER','其他']] as const

export function useLogRows(result: Ref<RuntimeLogsResult | undefined>, query: Ref<string>, level: Ref<string>) {
  // 一次响应只解析一次访问记录。输入关键词和切换级别时复用解析结果。
  const parsed = computed(() => {
    const data = result.value
    if (!data) return []
    return data.lines.map((line, index) => ({
      line, index,
      access: data.source === 'nginx_access' ? parseAccess(line) : null,
      severity: data.levels?.[index] ?? 'OTHER',
    }))
  })
  const entries = computed(() => {
    const keyword = query.value.trim().toLowerCase()
    return keyword ? parsed.value.filter(e => e.line.toLowerCase().includes(keyword)) : parsed.value
  })
  const rows = computed(() => {
    const key = level.value
    return key ? entries.value.filter(e => e.severity === key) : entries.value
  })
  const filters = computed(() => {
    const counts = new Map<string, number>()
    for (const { severity } of entries.value) counts.set(severity, (counts.get(severity) ?? 0) + 1)
    return levels.map(([key, title]) => ({
      key, title, count: key ? counts.get(key) ?? 0 : entries.value.length,
    }))
  })
  return { rows, filters }
}
