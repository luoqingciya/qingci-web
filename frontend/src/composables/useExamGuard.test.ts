import { describe, expect, it } from 'vitest'

import { BLOCKED_EVENTS, isPasteShortcut } from './useExamGuard'

describe('isPasteShortcut', () => {
  it('识别 Ctrl+V 与 ⌘+V', () => {
    expect(isPasteShortcut({ key: 'v', ctrlKey: true, metaKey: false })).toBe(true)
    expect(isPasteShortcut({ key: 'v', ctrlKey: false, metaKey: true })).toBe(true)
  })

  it('大写 V 也算（Shift / Caps Lock 下 key 是 V）', () => {
    expect(isPasteShortcut({ key: 'V', ctrlKey: true, metaKey: false })).toBe(true)
  })

  it('不按修饰键的 v 不是粘贴', () => {
    expect(isPasteShortcut({ key: 'v', ctrlKey: false, metaKey: false })).toBe(false)
  })

  it('其它组合键不算（Ctrl+C / Ctrl+A）', () => {
    expect(isPasteShortcut({ key: 'c', ctrlKey: true, metaKey: false })).toBe(false)
    expect(isPasteShortcut({ key: 'a', ctrlKey: true, metaKey: false })).toBe(false)
  })
})

describe('BLOCKED_EVENTS', () => {
  it('覆盖复制、粘贴、剪切与右键菜单', () => {
    expect([...BLOCKED_EVENTS]).toEqual(['copy', 'paste', 'cut', 'contextmenu'])
  })
})
