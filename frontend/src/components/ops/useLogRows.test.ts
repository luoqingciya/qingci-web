import { expect, it, vi } from 'vitest'
import { ref, shallowRef } from 'vue'
import type { RuntimeLogsResult } from '../../api/ops'
import { parseAccess } from '../../utils/accessLog'
import { useLogRows } from './useLogRows'

vi.mock('../../utils/accessLog', { spy: true })

it('增量输入和切换级别复用同一批访问日志的解析结果，切换来源清除旧行', () => {
  const result = shallowRef<RuntimeLogsResult>({
    source: 'nginx_access',
    lines: Array.from({ length: 1000 }, (_, i) =>
      `127.0.0.1 - - [26/Dec/2026:03:02:01 +0800] "GET /${i % 2 ? 'index' : 'home'} HTTP/1.1" 200 1024`),
    levels: Array.from({ length: 1000 }, (_, i) => i % 4 === 1 ? 'WARNING' : 'INFO'),
  } as RuntimeLogsResult)
  const query = ref('')
  const level = ref('')
  const { rows, filters } = useLogRows(result, query, level)
  expect(rows.value).toHaveLength(1000)
  for (const char of 'INDEX') {
    query.value += char
    expect(rows.value).toHaveLength(500)
  }
  level.value = 'WARNING'
  expect(rows.value).toHaveLength(250)
  expect(rows.value[0]?.access?.path).toBe('/index')
  expect(filters.value.map(f => f.count)).toEqual([500, 0, 250, 250, 0, 0])
  expect(parseAccess).toHaveBeenCalledTimes(1000)

  query.value = level.value = ''
  result.value = { ...result.value, source: 'app', lines: ['新记录'], levels: [] }
  expect(rows.value).toEqual([{ line: '新记录', index: 0, access: null, severity: 'OTHER' }])
  expect(filters.value.map(f => f.count)).toEqual([1, 0, 0, 0, 0, 1])
})
