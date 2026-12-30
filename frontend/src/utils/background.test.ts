import { expect, it } from 'vitest'
import { backgroundSource } from './background'

it('仅在窄屏或节流模式为受托管的站点图片选择小图', () => {
  const name = 'a'.repeat(32) + '.webp'
  const path = '/uploads/site/2026/12/' + name
  const small = '/api/v1/home/background/' + name
  expect(backgroundSource(path, 390)).toBe(small)
  expect(backgroundSource(path, 1440)).toBe(path)
  expect(backgroundSource(path, 1440, { saveData: true })).toBe(small)
  expect(backgroundSource(path, 1440, { effectiveType: 'slow-2g' })).toBe(small)
  for (const url of ['https://cdn.test' + path, path + '?v=2', path.replace('site', 'share')]) {
    expect(backgroundSource(url, 390)).toBe(url)
  }
})
