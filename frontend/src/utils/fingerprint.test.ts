import { describe, expect, it } from 'vitest'

import {
  FONT_CANDIDATES,
  composeFingerprint,
  detectFonts,
  fnv1a,
} from './fingerprint'

describe('fnv1a', () => {
  it('空串返回 FNV 偏移基准值', () => {
    // 已知答案：FNV-1a 32 位的 offset basis 就是 0x811c9dc5
    expect(fnv1a('')).toBe('811c9dc5')
  })

  it('固定输出 8 位十六进制', () => {
    for (const value of ['a', 'qingci-web', '中文字符串', '🙂']) {
      expect(fnv1a(value)).toMatch(/^[0-9a-f]{8}$/)
    }
  })

  it('同一输入结果稳定', () => {
    expect(fnv1a('qingci-web')).toBe(fnv1a('qingci-web'))
  })

  it('不同输入结果不同', () => {
    const inputs = ['a', 'b', 'ab', 'ba', 'qingci', 'qingci-web']
    const hashes = new Set(inputs.map(fnv1a))
    expect(hashes.size).toBe(inputs.length)
  })
})

describe('detectFonts', () => {
  it('只保留宽度与基准不同的字体', () => {
    // 只有 Arial 与 Georgia「可用」
    const measure = (font: string): number => {
      if (font.includes('Arial') || font.includes('Georgia')) return 123
      return 100
    }

    expect(detectFonts(measure)).toBe('Arial|Georgia')
  })

  it('全部不可用时返回空串', () => {
    expect(detectFonts(() => 100)).toBe('')
  })

  it('返回值顺序与候选列表一致，保证指纹可复现', () => {
    // 基准字体（monospace）与候选字体宽度不同 → 全部判定为可用
    const measure = (font: string): number => (font === 'monospace' ? 100 : 111)
    expect(detectFonts(measure)).toBe(FONT_CANDIDATES.join('|'))
  })
})

describe('composeFingerprint', () => {
  it('带版本前缀，长度受控', () => {
    const value = composeFingerprint('canvas', 'fonts')
    expect(value).toMatch(/^v1-[0-9a-f]{8}$/)
    expect(value.length).toBeLessThanOrEqual(128)
  })

  it('任一信号变化都会改变结果', () => {
    const base = composeFingerprint('canvas', 'fonts')
    expect(composeFingerprint('canvas2', 'fonts')).not.toBe(base)
    expect(composeFingerprint('canvas', 'fonts2')).not.toBe(base)
  })

  it('两个信号不会互相串位', () => {
    // "a" + "bc" 与 "ab" + "c" 必须区分开，否则拼接要加分隔符
    expect(composeFingerprint('a', 'bc')).not.toBe(composeFingerprint('ab', 'c'))
  })
})
