/**
 * 把 User-Agent 解析成给人看的设备名。
 *
 * 不引 UA 解析库：只需要「浏览器 · 系统」这一层信息，库的体积远大于它带来的价值，
 * 而且那些库的规则表动辄几百 KB。这里的判据只有两条：够用、可测。
 */

function detectBrowser(ua: string): string {
  // 顺序要紧：Edge / Opera / Chrome 的 UA 里都含 "Safari"，
  // Chrome 的 UA 里还含 "Edg"，所以必须从最具体的往最泛的判。
  if (/Edg[A-Z]?\//.test(ua)) return 'Edge'
  if (/OPR\/|Opera/.test(ua)) return 'Opera'
  if (/Firefox\//.test(ua)) return 'Firefox'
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
