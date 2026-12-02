/**
 * 外观变量推导（夜空深色 + 樱粉/天青）。
 *
 * 后台只能改**少量**参数（背景图、模糊、遮罩、主色、副色），
 * 但前端需要用到更多派生值（半透明主色、渐变、发光阴影……）。
 * 这些派生规则集中在这里，是**纯函数**，因此可以直接单测——
 * 颜色推导算错是很难靠肉眼发现的（差一点点看着都「还行」）。
 *
 * 默认值必须与 `styles/global.css` 的 `:root` 保持一致：
 * 后端返回的 theme 允许缺字段，缺的项就落回这里的默认值。
 */
import type { SiteTheme } from '../api/types'

export const DEFAULT_ACCENT = '#d3bc8e'
export const DEFAULT_ACCENT_SECONDARY = '#f4ead0'
/** 渐变中间色。默认配色（原神金）是**单色相**的三档金：
 *  中金 → 浅金 → 最浅金。不要在这里引入第二个色相（早期用过紫），
 *  否则主按钮与渐变预览上会出现一段与暖金体系冲突的冷色。 */
export const GRADIENT_MID = '#e8d8ae'

/** `#RRGGBB` / `#RGB` → `rgba(r, g, b, a)`。非法输入返回空串，由调用方跳过。 */
export function hexToRgba(hex: string, alpha: number): string {
  const value = hex.trim().replace(/^#/, '')
  const expanded =
    value.length === 3
      ? value
          .split('')
          .map((char) => char + char)
          .join('')
      : value
  if (!/^[0-9a-fA-F]{6}$/.test(expanded)) return ''

  const r = Number.parseInt(expanded.slice(0, 2), 16)
  const g = Number.parseInt(expanded.slice(2, 4), 16)
  const b = Number.parseInt(expanded.slice(4, 6), 16)
  const clamped = Math.min(1, Math.max(0, alpha))
  return `rgba(${r}, ${g}, ${b}, ${clamped})`
}

/** `#RRGGBB` → `[r, g, b]`；非法返回 null。 */
function parseHex(hex: string): [number, number, number] | null {
  const value = hex.trim().replace(/^#/, '')
  const expanded =
    value.length === 3
      ? value
          .split('')
          .map((char) => char + char)
          .join('')
      : value
  if (!/^[0-9a-fA-F]{6}$/.test(expanded)) return null
  return [
    Number.parseInt(expanded.slice(0, 2), 16),
    Number.parseInt(expanded.slice(2, 4), 16),
    Number.parseInt(expanded.slice(4, 6), 16),
  ]
}

/** sRGB 单通道 → 线性值（WCAG 2.x 相对亮度的第一步）。 */
function srgbToLinear(channel: number): number {
  const value = channel / 255
  return value <= 0.03928 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4
}

/** WCAG 相对亮度，范围 0（黑）~ 1（白）。非法颜色返回 null。 */
export function relativeLuminance(hex: string): number | null {
  const rgb = parseHex(hex)
  if (!rgb) return null
  const [r, g, b] = rgb.map(srgbToLinear)
  return 0.2126 * r + 0.7152 * g + 0.0722 * b
}

/**
 * 主色底上该用深字还是浅字。
 *
 * 默认金色底配深棕字是设计稿定的；但管理员换成深蓝/深紫后，深棕字对比度
 * 会掉到 1.5:1 以下（几乎看不见）。这里按相对亮度取对比更强的那个：
 * 0.179 是黑白两色对比度相等的位置，超过它用深字、否则用浅字。
 */
export function contrastTextOn(accent: string): string {
  const luminance = relativeLuminance(accent)
  if (luminance === null) return '#1b1608'
  return luminance > 0.179 ? '#1b1608' : '#ffffff'
}

/** 校验 `#RRGGBB`，用于后台表单。 */
export function isValidHexColor(value: string): boolean {
  return /^#[0-9a-fA-F]{6}$/.test(value.trim())
}

/**
 * 把「外观」表单组装成提交给后端的 `theme` 增量对象。
 *
 * **必须是嵌套对象**（`payload.theme = {...}`），不能把这些键平铺到请求体顶层：
 * 后端的 `SiteConfigUpdate` 里 `background_image` / `background_blur` … 都属于
 * `theme` 子模型，顶层没有同名字段；pydantic 默认忽略未知字段，平铺的结果是
 * 请求体被解析成空对象，后端抛 `10001 没有需要更新的字段`
 * ——表现就是「上传了背景图、点保存没反应」。
 *
 * 颜色两项若格式非法返回 `{ error }`，调用方据此提示、不再发请求。
 */
export function buildThemePatch(
  theme: SiteTheme,
): { patch: Record<string, unknown>; error: null } | { patch: null; error: string } {
  const patch: Record<string, unknown> = {}
  for (const [key, value] of Object.entries(theme)) {
    // Object.entries 会把值放宽成 string | number | boolean，
    // 只有颜色两项是字符串，且需要校验格式
    if (
      (key === 'accent' || key === 'accent_secondary') &&
      typeof value === 'string' &&
      value &&
      !isValidHexColor(value)
    ) {
      return { patch: null, error: '主色必须是 #RRGGBB 形式' }
    }
    patch[key] = value
  }
  return { patch, error: null }
}

/**
 * 由站点设置推导出要写入 `documentElement` 的 CSS 变量。
 *
 * 只返回**非默认**的项：默认值已经在 global.css 里了，
 * 重复写入会让「清空自定义」变成「写回默认」，反而不好排查。
 */
export function buildThemeVars(theme: SiteTheme | null | undefined): Record<string, string> {
  const vars: Record<string, string> = {}
  if (!theme) return vars

  const accent = theme.accent || DEFAULT_ACCENT
  const secondary = theme.accent_secondary || DEFAULT_ACCENT_SECONDARY

  if (theme.background_image) {
    // 用引号包住，路径里出现括号或空格也不会破坏 url()
    vars['--bg-image'] = `url("${theme.background_image}")`
  }
  if (typeof theme.background_blur === 'number') {
    vars['--bg-blur'] = `${theme.background_blur}px`
  }
  if (typeof theme.background_dim === 'number') {
    vars['--bg-dim'] = `${theme.background_dim}%`
  }
  vars['--bg-attachment'] = theme.background_fixed ? 'fixed' : 'scroll'

  if (theme.accent) {
    vars['--color-accent'] = accent
    const soft = hexToRgba(accent, 0.15)
    if (soft) vars['--color-accent-soft'] = soft
    const border = hexToRgba(accent, 0.55)
    if (border) vars['--color-accent-border'] = border
    // --shadow-glow 不再由这里写：它是「1px 描边」而不是模糊发光，
    // 直接由 --color-accent-border 派生（见 global.css 的 :root）。
    // 早期这里写 `0 0 28px -8px rgba(...)`，把已经废弃的发光效果又插了回来。
    vars['--color-on-accent'] = contrastTextOn(accent)
    const primary = hexToRgba(accent, 0.75)
    if (primary) vars['--shadow-primary'] = `0 8px 22px -10px ${primary}`
    const primaryHover = hexToRgba(accent, 0.9)
    if (primaryHover) vars['--shadow-primary-hover'] = `0 12px 28px -10px ${primaryHover}`
  }
  if (theme.accent_secondary) {
    vars['--color-accent-2'] = secondary
  }
  if (theme.accent || theme.accent_secondary) {
    // 三段渐变的中段是**暖金体系专用**的。换成樱粉/天青/薄荷等预设时，
    // 中间硬插一段金色会让渐变浑浊——只有默认金配色才用三段。
    const isDefaultGold =
      accent.toLowerCase() === DEFAULT_ACCENT.toLowerCase() &&
      secondary.toLowerCase() === DEFAULT_ACCENT_SECONDARY.toLowerCase()
    vars['--gradient-accent'] = isDefaultGold
      ? `linear-gradient(120deg, ${accent} 0%, ${GRADIENT_MID} 52%, ${secondary} 100%)`
      : `linear-gradient(120deg, ${accent} 0%, ${secondary} 100%)`
  }

  return vars
}

/** 本模块负责的 CSS 变量。写入前会先清空这些，保证重复应用与「恢复默认」都幂等。 */
export const MANAGED_THEME_VARS = [
  '--bg-image',
  '--bg-blur',
  '--bg-dim',
  '--bg-attachment',
  '--color-accent',
  '--color-accent-2',
  '--color-accent-soft',
  '--color-accent-border',
  '--color-on-accent',
  '--gradient-accent',
  // --shadow-glow 已不由本模块写入，但仍要在切换主题时清掉旧的内联值
  '--shadow-glow',
  '--shadow-primary',
  '--shadow-primary-hover',
] as const

/** 把变量写到根元素上；先清空本模块管理的变量，未提供的项即回到样式表默认值。 */
export function applyThemeVars(
  vars: Record<string, string>,
  root: HTMLElement | null = typeof document === 'undefined' ? null : document.documentElement,
): void {
  if (!root) return
  for (const name of MANAGED_THEME_VARS) {
    root.style.removeProperty(name)
  }
  for (const [name, value] of Object.entries(vars)) {
    if (value) root.style.setProperty(name, value)
  }
}
