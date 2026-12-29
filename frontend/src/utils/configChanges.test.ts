import { describe, expect, it } from 'vitest'
import { changedKeys } from './configChanges'

describe('配置改动与核对', () => {
  it('忽略未提交字段和具有相同值的嵌套配置', () => {
    const saved = { site_name: '清辞', social_links: [{ name: '主页', url: '/' }], theme: { background_dim: 60 } }
    const draft = structuredClone(saved)
    expect(changedKeys(saved, { theme: draft.theme })).toEqual([])
    draft.social_links[0].name = '个人主页'
    expect(changedKeys(saved, draft)).toEqual(['social_links'])
    draft.social_links[0].name = '主页'
    expect(changedKeys(saved, draft)).toEqual([])
  })
  it('保留清空、关闭与零值', () => {
    expect(changedKeys({ title: '标题', enabled: true, dim: 25 }, { title: '', enabled: false, dim: 0 }))
      .toEqual(['title', 'enabled', 'dim'])
  })
})
