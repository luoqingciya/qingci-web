import { expect, it } from 'vitest'
import { parseAccess } from './accessLog'

it('extracts the request time after the year and retains IPv6 and query parameters', () => {
  const line = '2001:db8::1 - - [24/Dec/2026:08:03:47 +0000] "GET /api/v1/ops?tab=logs HTTP/2.0" 200 126'
  expect(parseAccess(line)).toMatchObject({
    ip: '2001:db8::1',
    time: '08:03:47',
    path: '/api/v1/ops?tab=logs',
    status: '200',
    method: 'GET',
  })
})

it('keeps unstructured lines in the raw viewer', () => {
  expect(parseAccess('unknown format')).toBeNull()
})
