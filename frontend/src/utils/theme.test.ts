import { describe, expect, it } from 'vitest'

import type { SiteTheme } from '../api/types'
import {
  DEFAULT_ACCENT,
  DEFAULT_ACCENT_SECONDARY,
  GRADIENT_MID,
  buildThemePatch,
  buildThemeVars,
  hexToRgba,
  isValidHexColor,
} from './theme'

function theme(overrides: Partial<SiteTheme> = {}): SiteTheme {
  return {
    background_image: null,
    background_blur: 6,
    background_dim: 58,
    background_fixed: true,
    accent: null,
    accent_secondary: null,
    ...overrides,
  }
}

describe('hexToRgba', () => {
  it('把 #RRGGBB 转成 rgba', () => {
    expect(hexToRgba('#ff9ec7', 0.15)).toBe('rgba(255, 158, 199, 0.15)')
  })

  it('支持 #RGB 简写', () => {
    expect(hexToRgba('#fff', 1)).toBe('rgba(255, 255, 255, 1)')
    expect(hexToRgba('#f0a', 0.5)).toBe('rgba(255, 0, 170, 0.5)')
  })

  it('忽略大小写与首尾空格', () => {
    expect(hexToRgba('  #FF9EC7  ', 0.2)).toBe('rgba(255, 158, 199, 0.2)')
  })

  it('非法输入返回空串，交给调用方跳过', () => {
    expect(hexToRgba('', 0.5)).toBe('')
    expect(hexToRgba('#12345', 0.5)).toBe('')
    expect(hexToRgba('rgb(1,2,3)', 0.5)).toBe('')
    expect(hexToRgba('红色', 0.5)).toBe('')
  })

  it('alpha 越界时收敛到 [0, 1]', () => {
    expect(hexToRgba('#000000', -1)).toBe('rgba(0, 0, 0, 0)')
    expect(hexToRgba('#000000', 5)).toBe('rgba(0, 0, 0, 1)')
  })
})

describe('isValidHexColor', () => {
  it('只接受 #RRGGBB', () => {
    expect(isValidHexColor('#ff9ec7')).toBe(true)
    expect(isValidHexColor('#FF9EC7')).toBe(true)
    expect(isValidHexColor('#fff')).toBe(false)
    expect(isValidHexColor('ff9ec7')).toBe(false)
    expect(isValidHexColor('#ff9ec')).toBe(false)
  })
})

describe('buildThemeVars', () => {
  it('没有背景图时不写 --bg-image，露出默认夜空渐变', () => {
    const vars = buildThemeVars(theme())

    expect(vars).not.toHaveProperty('--bg-image')
    expect(vars['--bg-attachment']).toBe('fixed')
  })

  it('背景图用引号包住，路径含空格或括号也不会破坏 url()', () => {
    const vars = buildThemeVars(theme({ background_image: '/uploads/site/a (1).webp' }))

    expect(vars['--bg-image']).toBe('url("/uploads/site/a (1).webp")')
  })

  it('模糊与遮罩按单位拼接', () => {
    const vars = buildThemeVars(theme({ background_blur: 12, background_dim: 70 }))

    expect(vars['--bg-blur']).toBe('12px')
    expect(vars['--bg-dim']).toBe('70%')
  })

  it('背景不固定时切成 scroll', () => {
    expect(buildThemeVars(theme({ background_fixed: false }))['--bg-attachment']).toBe('scroll')
  })

  it('自定义主色会同时推导半透明底、发光与渐变', () => {
    const vars = buildThemeVars(theme({ accent: '#7ee7c7', accent_secondary: '#7fd7ff' }))

    expect(vars['--color-accent']).toBe('#7ee7c7')
    expect(vars['--color-accent-2']).toBe('#7fd7ff')
    expect(vars['--color-accent-soft']).toBe('rgba(126, 231, 199, 0.15)')
    expect(vars['--shadow-glow']).toContain('rgba(126, 231, 199, 0.5)')
    expect(vars['--gradient-accent']).toBe(
      `linear-gradient(120deg, #7ee7c7 0%, ${GRADIENT_MID} 52%, #7fd7ff 100%)`,
    )
  })

  it('只给主色时副色落回默认值，渐变两端仍完整', () => {
    const vars = buildThemeVars(theme({ accent: '#ffb178' }))

    expect(vars['--color-accent']).toBe('#ffb178')
    expect(vars['--color-accent-2']).toBeUndefined()
    expect(vars['--gradient-accent']).toContain(DEFAULT_ACCENT_SECONDARY)
  })

  it('完全没配置主色时不写主色相关变量，全部走样式表默认值', () => {
    const vars = buildThemeVars(theme())

    expect(vars['--color-accent']).toBeUndefined()
    expect(vars['--gradient-accent']).toBeUndefined()
    expect(vars['--shadow-glow']).toBeUndefined()
  })

  it('theme 为 null 时返回空对象', () => {
    expect(buildThemeVars(null)).toEqual({})
    expect(buildThemeVars(undefined)).toEqual({})
  })

  it('默认常量与 global.css 保持一致', () => {
    // 这两个值同时写在 global.css 与这里，改一处必须改另一处
    expect(DEFAULT_ACCENT).toBe('#ff9ec7')
    expect(DEFAULT_ACCENT_SECONDARY).toBe('#7fd7ff')
  })
})

describe('buildThemePatch', () => {
  // 这条契约曾被违反过：save() 把 theme 的键平铺到请求体顶层，
  // 后端 SiteConfigUpdate 里这些键都属于 theme 子模型，顶层不认识 →
  // pydantic 忽略未知字段 → 请求体变空 → 报「没有需要更新的字段」，
  // 用户看到的现象就是「上传背景图后点保存没反应」。
  it('返回嵌套 patch，键名与后端 theme 子模型一致', () => {
    const { patch, error } = buildThemePatch(theme({ background_image: '/uploads/site/a.webp' }))

    expect(error).toBeNull()
    expect(patch).toEqual({
      background_image: '/uploads/site/a.webp',
      background_blur: 6,
      background_dim: 58,
      background_fixed: true,
      accent: null,
      accent_secondary: null,
    })
  })

  it('合法主色原样保留', () => {
    const { patch, error } = buildThemePatch(theme({ accent: '#ffb178' }))

    expect(error).toBeNull()
    expect(patch?.accent).toBe('#ffb178')
  })

  it('非法主色返回错误且不给 patch', () => {
    const { patch, error } = buildThemePatch(theme({ accent: 'ffb178' }))

    expect(patch).toBeNull()
    expect(error).toBe('主色必须是 #RRGGBB 形式')
  })

  it('空字符串主色视为「留空用默认」，不报错', () => {
    const { patch, error } = buildThemePatch(theme({ accent: '' }))

    expect(error).toBeNull()
    expect(patch?.accent).toBe('')
  })
})
