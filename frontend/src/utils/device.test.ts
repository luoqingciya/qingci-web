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
    // 兼容 Android 的鸿蒙：UA 里**同时**含 Android 与 HarmonyOS —— 判断顺序反了就会判成 Android。
    // 这条 UA 里没有品牌标识（无 HuaweiBrowser），即鸿蒙自带的 WebView，故浏览器判为「鸿蒙浏览器」。
    const harmonyOnAndroid =
      'Mozilla/5.0 (Linux; Android 12; HarmonyOS; ALN-AL00) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/114.0.0.0 Mobile Safari/537.36'
    expect(describeDevice(harmonyOnAndroid)).toBe('鸿蒙浏览器 · HarmonyOS')

    // 纯血鸿蒙（HarmonyOS NEXT）：用 OpenHarmony / ArkWeb 标识
    const harmonyNext =
      'Mozilla/5.0 (Phone; OpenHarmony 5.0) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/114.0.0.0 Safari/537.36 ArkWeb/4.1.6.1 Mobile'
    expect(describeDevice(harmonyNext)).toBe('鸿蒙浏览器 · HarmonyOS')
  })

  /**
   * 这一组是本次修复的核心判据：UA 里**全部含 `Chrome/`**（有的还含 `Safari/`），
   * 但内核不等于品牌 —— 一条都不许显示成 Chrome。
   */
  it('带 Chrome 内核的国产浏览器要判出品牌，而不是显示成 Chrome', () => {
    const cases: Array<[string, string]> = [
      // 华为浏览器（鸿蒙）：UA 里同时有 Chrome/ 与 HuaweiBrowser/
      [
        'Mozilla/5.0 (Linux; Android 12; HarmonyOS; ALN-AL00) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/114.0.0.0 HuaweiBrowser/14.0.3.311 Mobile Safari/537.36',
        '华为浏览器 · HarmonyOS',
      ],
      // 纯血鸿蒙（HarmonyOS NEXT）的原生浏览器：ArkWeb 与 HuaweiBrowser 同时在
      [
        'Mozilla/5.0 (Phone; HarmonyOS 5.0) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/114.0.0.0 Safari/537.36 ArkWeb/4.1.6.1 Mobile HuaweiBrowser/14.0.3.311',
        '华为浏览器 · HarmonyOS',
      ],
      [
        'Mozilla/5.0 (Linux; Android 13) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/110.0.0.0 QQBrowser/14.0 Mobile Safari/537.36',
        'QQ 浏览器 · Android',
      ],
      [
        'Mozilla/5.0 (Windows NT 10.0; WOW64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/86.0.4240.198 Safari/537.36 QIHU 360SE',
        '360 浏览器 · Windows',
      ],
      [
        'Mozilla/5.0 (Linux; Android 12) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/100.0.4896.58 Mobile Safari/537.36 Quark/6.0.0.220',
        '夸克浏览器 · Android',
      ],
      // 夸克 PC 版的标识是 QuarkPC/，与移动版的 Quark/ 不同。
      // 这条是**用户实际报上来的 UA**（曾被显示成 Chrome）。
      [
        'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/144.0.0.0 Safari/537.36 QuarkPC/7.4.0.1013',
        '夸克浏览器 · Windows',
      ],
      // 夸克手机版（跑在鸿蒙上）：平台串里同时有 `Android 13` 与 `OpenHarmony 7.0`，
      // 系统必须判成 HarmonyOS 而不是 Android；浏览器标识仍是 `Quark/`。
      [
        'Mozilla/5.0 (phone; Android 13; OpenHarmony 7.0) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/114.0.0.0 Safari/537.36 ArkWeb/4.1.6.1 Mobile Quark/7.4.6.681',
        '夸克浏览器 · HarmonyOS',
      ],
      [
        'Mozilla/5.0 (Windows NT 10.0; WOW64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/69.0.3497.100 Safari/537.36 QIHU 360EE',
        '360 浏览器 · Windows',
      ],
      [
        'Mozilla/5.0 (Windows NT 10.0; WOW64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/80.0.3987.87 Safari/537.36 MetaSr 1.0',
        '搜狗浏览器 · Windows',
      ],
      [
        'Mozilla/5.0 (Windows NT 6.1; WOW64) AppleWebKit/535.11 (KHTML, like Gecko) Chrome/17.0.963.84 Safari/535.11 LBBROWSER',
        '猎豹浏览器 · Windows',
      ],
      [
        'Mozilla/5.0 (Linux; U; Android 13; zh-CN; V2183A Build/TP1A.220624.014) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/108.0.0.0 Mobile Safari/537.36 VivoBrowser/19.0.0.0',
        'vivo 浏览器 · Android',
      ],
    ]

    for (const [ua, expected] of cases) {
      expect(describeDevice(ua), ua).toBe(expected)
    }
  })

  it('iOS 上的第三方浏览器换了标识，也不能兜底成 Safari', () => {
    // 这四个 UA 里都没有 Chrome/，只有 Safari/ —— 只写桌面端标识就会全部误判成 Safari
    const edgios =
      'Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) EdgiOS/120.0.2210.99 Version/17.0 Mobile/15E148 Safari/604.1'
    expect(describeDevice(edgios)).toBe('Edge · iOS')

    const opios =
      'Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) OPiOS/2.2.0.11280 Mobile/15E148 Safari/9537.53'
    expect(describeDevice(opios)).toBe('Opera · iOS')

    const fxiOS =
      'Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) FxiOS/120.0 Mobile/15E148 Safari/605.1.15'
    expect(describeDevice(fxiOS)).toBe('Firefox · iOS')

    const crios =
      'Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/120.0.6099.119 Mobile/15E148 Safari/604.1'
    expect(describeDevice(crios)).toBe('Chrome · iOS')
  })

  it('在 App 里打开的网页要说清是哪个 App，不能显示成 Chrome', () => {
    // 微信 iOS：没有 ; wv、也没有 Safari/，只判内核会得到空字符串
    const wechatIos =
      'Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148 MicroMessenger/8.0.47(0x18002f2c) NetType/WIFI Language/zh_CN'
    expect(describeDevice(wechatIos)).toBe('微信内置浏览器 · iOS')

    const wechatAndroid =
      'Mozilla/5.0 (Linux; Android 13; PGT-AN00 Build/HUAWEIPGT-AN00; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/116.0.0.0 Mobile Safari/537.36 XWEB/1160065 MicroMessenger/8.0.47.2560(0x28002F30) NetType/WIFI Language/zh_CN'
    expect(describeDevice(wechatAndroid)).toBe('微信内置浏览器 · Android')

    const qqAndroid =
      'Mozilla/5.0 (Linux; Android 13; PGT-AN00 Build/HUAWEIPGT-AN00; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/116.0.0.0 Mobile Safari/537.36 V1_AND_SQ_8.9.63_4384_YYB_D QQ/8.9.63.11325 NetType/WIFI'
    expect(describeDevice(qqAndroid)).toBe('QQ 内置浏览器 · Android')
  })

  it('认不出是哪个 App 的 WebView，至少要说清「不是浏览器」', () => {
    // `; wv)` 是安卓 / 鸿蒙 WebView 的通用标记
    const androidWebView =
      'Mozilla/5.0 (Linux; Android 12; SM-G991B Build/SP1A.210812.016; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/120.0.0.0 Mobile Safari/537.36'
    expect(describeDevice(androidWebView)).toBe('应用内浏览器 · Android')
  })

  it('鸿蒙自带 WebView 没有品牌标识时，也不该显示成 Chrome', () => {
    const arkweb =
      'Mozilla/5.0 (Phone; OpenHarmony 5.0) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/114.0.0.0 Safari/537.36 ArkWeb/4.1.6.1 Mobile'
    expect(describeDevice(arkweb)).toBe('鸿蒙浏览器 · HarmonyOS')
  })

  it('真 Chrome 仍显示 Chrome，不被上面的品牌规则误伤', () => {
    expect(describeDevice(CHROME_WIN)).toBe('Chrome · Windows')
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
