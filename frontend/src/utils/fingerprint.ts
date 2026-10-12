/**
 * 轻量设备指纹（规划书 11.6）。
 *
 * 目的**不是**精确追踪个人，而是在同一场考试内识别「同一台设备多次登录」，
 * 因此只用两项开销极低、无需权限、不涉及持久化存储的信号：
 *
 * 1. canvas 渲染指纹——字体栅格化、抗锯齿、颜色处理的实现差异；
 * 2. 字体探测指纹——本地安装了哪些字体（逐个测文本宽度）。
 *
 * 两者都只在内存中计算，不写 Cookie / localStorage，考试结束即消失。
 */

/** FNV-1a 32 位哈希，输出 8 位十六进制。纯函数，便于单测。 */
export function fnv1a(value: string): string {
  let hash = 0x811c9dc5
  for (let index = 0; index < value.length; index += 1) {
    hash ^= value.charCodeAt(index)
    // 乘以 16777619（FNV 质数），用移位避免超出 32 位整数精度
    hash = (hash + ((hash << 1) + (hash << 4) + (hash << 7) + (hash << 8) + (hash << 24))) >>> 0
  }
  return hash.toString(16).padStart(8, '0')
}

/** 探测用的字体栈，覆盖三平台常见默认字体。 */
export const FONT_CANDIDATES = [
  'Arial',
  'Courier New',
  'Georgia',
  'Times New Roman',
  'Verdana',
  'Microsoft YaHei',
  'SimSun',
  'PingFang SC',
  'Hiragino Sans GB',
  'Noto Sans CJK SC',
  'WenQuanYi Micro Hei',
] as const

/** 基准串：包含中英文、数字与标点，宽度差异更容易体现。 */
const FONT_PROBE_TEXT = 'mmmmmmmmmmlli中文字宽测试0123456789'

/**
 * 字体探测：逐个比较候选字体与基准字体的文本宽度。
 * 宽度不同说明该字体可用。返回可用字体的有序拼接。
 *
 * `measure` 由调用方注入，使本函数可在没有 DOM 的测试环境里验证。
 */
export function detectFonts(measure: (font: string) => number): string {
  const baseline = measure('monospace')
  const available: string[] = []
  for (const font of FONT_CANDIDATES) {
    // 兜底字体用 monospace：候选字体存在时会覆盖它，宽度随之变化
    if (measure(`"${font}", monospace`) !== baseline) {
      available.push(font)
    }
  }
  return available.join('|')
}

/** 由两项签名合成最终指纹。纯函数，便于单测。 */
export function composeFingerprint(canvasSignature: string, fontSignature: string): string {
  return `v1-${fnv1a(`${canvasSignature}::${fontSignature}`)}`
}

/** canvas 渲染签名。取不到 2D 上下文时返回空串（不阻断考试）。 */
export function canvasSignature(): string {
  try {
    const canvas = document.createElement('canvas')
    canvas.width = 240
    canvas.height = 60
    const context = canvas.getContext('2d')
    if (!context) return ''

    context.textBaseline = 'top'
    context.font = '14px "Arial"'
    context.fillStyle = '#f60'
    context.fillRect(0, 0, 120, 30)
    context.fillStyle = '#069'
    context.fillText('qingci-web 指纹测试 😀', 2, 16)
    context.fillStyle = 'rgba(102, 204, 0, 0.7)'
    context.fillText('qingci-web 指纹测试 😀', 4, 20)
    context.globalCompositeOperation = 'multiply'
    context.beginPath()
    context.arc(60, 30, 24, 0, Math.PI * 2)
    context.fill()

    return canvas.toDataURL()
  } catch {
    return ''
  }
}

/** 字体签名。`measureText` 不可用时返回空串。 */
export function fontSignature(): string {
  try {
    const canvas = document.createElement('canvas')
    const context = canvas.getContext('2d')
    if (!context) return ''
    return detectFonts((font) => {
      context.font = `16px ${font}`
      return context.measureText(FONT_PROBE_TEXT).width
    })
  } catch {
    return ''
  }
}

/** 采集设备指纹（canvas + 字体），返回 128 字符以内的短标识。 */
export function collectDeviceFingerprint(): string {
  return composeFingerprint(canvasSignature(), fontSignature())
}
