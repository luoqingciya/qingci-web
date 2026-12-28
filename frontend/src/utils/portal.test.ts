import { describe, expect, it } from 'vitest'
import { directoryItems } from './portal'

const origin = 'https://www.example.org'

describe('服务导航中的魔方', () => {
  it('没有自定义服务时也能从实用工具进入', () => {
    expect(directoryItems([], true, origin)).toMatchObject([
      { category: '实用工具', name: '三阶魔方复原', url: '/cube' },
    ])
  })

  it('保留不同域名的服务和管理员排序', () => {
    const items = [{ url: 'https://other.example.org/cube' }, { url: '/about' }]
    expect(directoryItems(items, true, origin).map(item => item.url)).toEqual([items[0]!.url, '/about', '/cube'])
    expect(directoryItems(items, false, origin)).toEqual(items)
  })

  it.each(['/cube', origin + '/cube/', '/cube?mode=demo#steps'])('已配置 %s 时复用现有入口，工具关闭时隐藏', url => {
    const items = [{ url, name: '我的魔方' }]
    expect(directoryItems(items, true, origin)).toEqual(items)
    expect(directoryItems(items, false, origin)).toEqual([])
  })
})
