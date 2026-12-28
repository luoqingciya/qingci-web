import { describe, expect, it } from 'vitest'
import { settingsSections, settingsTab } from './sections'

describe('站点设置分组', () => {
  it('支持每个分栏的直达链接和旧版备案链接', () => {
    for (const { key } of settingsSections) expect(settingsTab(key)).toBe(key)
    expect(settingsTab('compliance')).toBe('footer')
  })

  it('清除或传入无效分栏参数时回到基础与品牌', () => {
    for (const value of [undefined, null, '', 'unknown', ['modules', 'about']]) {
      expect(settingsTab(value)).toBe('general')
    }
  })

  it('每个草稿字段只属于一个分栏', () => {
    const fields = settingsSections.flatMap(tab => [...tab.fields])
    expect(fields.sort()).toEqual([
      'site_name', 'tagline', 'favicon', 'theme', 'home_mode', 'home_widgets', 'hero_images',
      'about_content', 'footer_text', 'social_links', 'icp', 'police', 'modules',
    ].sort())
  })
})
