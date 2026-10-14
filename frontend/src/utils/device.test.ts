import { describe, expect, it } from 'vitest'

import { describeDevice } from './device'

const CHROME_WIN =
  'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36'
const EDGE_WIN =
  'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36 Edg/120.0.0.0'
const SAFARI_IPHONE =
  'Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1'
const CHROME_ANDROID =
  'Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Mobile Safari/537.36'

describe('describeDevice', () => {
  it('识别常见的浏览器与系统组合', () => {
    expect(describeDevice(CHROME_WIN)).toBe('Chrome · Windows')
    expect(describeDevice(SAFARI_IPHONE)).toBe('Safari · iOS')
    expect(describeDevice(CHROME_ANDROID)).toBe('Chrome · Android')
  })

  it('鸿蒙要能与 Android 区分开', () => {
    // 兼容 Android 的鸿蒙：UA 里**同时**含 Android 与 HarmonyOS —— 判断顺序反了就会判成 Android
    const harmonyOnAndroid =
      'Mozilla/5.0 (Linux; Android 12; HarmonyOS; ALN-AL00) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/114.0.0.0 Mobile Safari/537.36'
    expect(describeDevice(harmonyOnAndroid)).toBe('Chrome · HarmonyOS')

    // 纯血鸿蒙（HarmonyOS NEXT）：用 OpenHarmony / ArkWeb 标识
    const harmonyNext =
      'Mozilla/5.0 (Phone; OpenHarmony 5.0) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/114.0.0.0 Safari/537.36 ArkWeb/4.1.6.1 Mobile'
    expect(describeDevice(harmonyNext)).toBe('Chrome · HarmonyOS')
  })

  it('真 Android 不会被误判成鸿蒙', () => {
    expect(describeDevice(CHROME_ANDROID)).toBe('Chrome · Android')
  })

  it('Edge 的 UA 里同时含 Chrome 与 Safari，仍要判成 Edge', () => {
    // 这是最容易判错的一种：顺序反了就会显示成 Chrome
    expect(describeDevice(EDGE_WIN)).toBe('Edge · Windows')
  })

  it('macOS 要能与 iOS 区分开', () => {
    const mac =
      'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Safari/605.1.15'
    expect(describeDevice(mac)).toBe('Safari · macOS')
  })

  it('认不出来时给「未知设备」，而不是空字符串', () => {
    expect(describeDevice(null)).toBe('未知设备')
    expect(describeDevice(undefined)).toBe('未知设备')
    expect(describeDevice('')).toBe('未知设备')
    expect(describeDevice('curl/8.4.0')).toBe('未知设备')
  })

  it('只认出系统时也不留空', () => {
    expect(describeDevice('Mozilla/5.0 (Windows NT 10.0)')).toBe('Windows')
  })
})
