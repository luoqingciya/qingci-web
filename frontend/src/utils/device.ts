/**
 * 把 User-Agent 解析成给人看的设备名。
 *
 * 不引 UA 解析库：只需要「浏览器 · 系统」这一层信息，库的体积远大于它带来的价值，
 * 而且那些库的规则表动辄几百 KB。这里的判据只有两条：够用、可测。
 */

/**
 * 浏览器**品牌**标识，顺序从最具体到最泛。
 *
 * ⚠️ 关键认识：`Chrome/`、`Safari/`、`AppleWebKit/` 是**内核**标识，不是品牌。
 * 华为 / QQ / 360 / 夸克这些浏览器都基于 Chromium，UA 里一律带 `Chrome/`；所有
 * WebKit 系（含 iOS 上的 Chrome、Edge、Opera）都带 `Safari/`。只判内核会把
 * 「华为浏览器」显示成「Chrome」——而用户想知道的是**用什么浏览器**。
 * 所以品牌必须全部判完，内核只能留到最后兜底。
 *
 * 同一品牌在 iOS 上常换一个标识（`EdgiOS/`、`OPiOS/`、`FxiOS/`、`CriOS/`），
 * 同一品牌在 PC / 移动端也常换标识（夸克移动版是 `Quark/`、**PC 版是 `QuarkPC/`**），
 * 只写其中一个会漏判，然后被兜底成内核名。故一律加 `i` 且把已知变体都写上。
 */
const BROWSER_BRANDS: Array<[RegExp, string]> = [
  [/Edg[A-Z]?\/|EdgiOS\//i, 'Edge'],
  [/OPR\/|OPiOS\/|Opera/i, 'Opera'],
  [/Vivaldi\//i, 'Vivaldi'],
  [/YaBrowser\//i, 'Yandex'],
  [/Brave\//i, 'Brave'],
  [/SamsungBrowser\//i, '三星浏览器'],
  [/HuaweiBrowser\//i, '华为浏览器'],
  [/HONORBrowser\//i, '荣耀浏览器'],
  [/QQBrowser/i, 'QQ 浏览器'],
  // 夸克：移动版 `Quark/`、PC 版 `QuarkPC/`
  [/Quark(PC)?\//i, '夸克浏览器'],
  [/UCBrowser\/|UBrowser|UCWEB/i, 'UC 浏览器'],
  [/MiuiBrowser\//i, '小米浏览器'],
  [/VivoBrowser\//i, 'vivo 浏览器'],
  [/HeyTapBrowser|OppoBrowser/i, 'OPPO 浏览器'],
  [/QihooBrowser|360SE|360EE|360Browser/i, '360 浏览器'],
  [/MetaSr|SogouMobileBrowser|SogouExplorer/i, '搜狗浏览器'],
  [/BIDUBrowser|BaiduBrowser|baidubrowser/i, '百度浏览器'],
  [/2345Explorer|2345chrome/i, '2345 浏览器'],
  [/LieBao|LBBROWSER/i, '猎豹浏览器'],
  [/Maxthon/i, '傲游浏览器'],
  [/TheWorld/i, '世界之窗'],
  [/Firefox\/|FxiOS/i, 'Firefox'],
]

/**
 * 应用内浏览器（WebView）。
 *
 * 这些 UA 同样带 `Chrome/`，但用户是在某个 App 里打开的网页 —— 说成「Chrome」
 * 会让人以为自己在用浏览器。放在品牌之后：真浏览器标识优先。
 */
const IN_APP_BROWSERS: Array<[RegExp, string]> = [
  [/MicroMessenger/i, '微信内置浏览器'],
  [/\bQQ\/\d/i, 'QQ 内置浏览器'],
  [/DingTalk/i, '钉钉内置浏览器'],
  [/AlipayClient/i, '支付宝内置浏览器'],
  [/Weibo/i, '微博内置浏览器'],
  [/Lark\//i, '飞书内置浏览器'],
]

function detectBrowser(ua: string): string {
  for (const [pattern, name] of BROWSER_BRANDS) {
    if (pattern.test(ua)) return name
  }
  for (const [pattern, name] of IN_APP_BROWSERS) {
    if (pattern.test(ua)) return name
  }

  // 安卓 / 鸿蒙 WebView 的通用标记：平台串里带 `; wv)`。带它的都不是浏览器本身。
  if (/;\s*wv\)/.test(ua)) return '应用内浏览器'

  // 鸿蒙自带的浏览器与 WebView：UA 里没有品牌标识，但绝不能因此显示成 Chrome。
  if (/ArkWeb\/|HarmonyOS|OpenHarmony/i.test(ua)) return '鸿蒙浏览器'

  // 到这一步还没命中品牌，才是真的 Chrome / Safari（用内核名当名字）
  if (/Chrome\/|CriOS\//.test(ua)) return 'Chrome'
  if (/Safari\//.test(ua)) return 'Safari'
  return ''
}

function detectOs(ua: string): string {
  if (/iPhone|iPad|iPod/.test(ua)) return 'iOS'
  // 鸿蒙必须排在 Android **之前**：兼容 Android 的鸿蒙设备，UA 里同时含 `Android`
  // 与 `HarmonyOS`（或 `OpenHarmony` / `ArkWeb`），顺序反了就会被判成 Android。
  if (/HarmonyOS|OpenHarmony|ArkWeb/i.test(ua)) return 'HarmonyOS'
  if (/Android/.test(ua)) return 'Android'
  if (/Windows/.test(ua)) return 'Windows'
  if (/Mac OS X|Macintosh/.test(ua)) return 'macOS'
  if (/Linux/.test(ua)) return 'Linux'
  return ''
}

/** 解析成「Chrome · Windows」这样的短文案；认不出来时返回「未知设备」。 */
export function describeDevice(ua: string | null | undefined): string {
  if (!ua) return '未知设备'
  const parts = [detectBrowser(ua), detectOs(ua)].filter(Boolean)
  return parts.length ? parts.join(' · ') : '未知设备'
}
