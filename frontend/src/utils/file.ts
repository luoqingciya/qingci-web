/**
 * 文件选择相关的小工具。
 *
 * `<input accept>` 只约束**系统文件选择器**，拖拽进来的文件完全不经过它。
 * 所以判断「这个文件能不能收」必须自己再做一次，否则用户拖进一个 50MB 的
 * 视频，要等上传接口报错才知道不行。
 */

/** 判断文件是否命中 `accept` 规则（支持 `.ext`、`image/*`、`image/png` 三种写法）。 */
export function matchesAccept(file: File, accept?: string): boolean {
  if (!accept) return true
  const rules = accept
    .split(',')
    .map((rule) => rule.trim().toLowerCase())
    .filter(Boolean)
  if (!rules.length) return true

  const name = file.name.toLowerCase()
  const type = (file.type || '').toLowerCase()
  return rules.some((rule) => {
    if (rule.startsWith('.')) return name.endsWith(rule)
    // `image/*` → 前缀 `image/`
    if (rule.endsWith('/*')) return type.startsWith(rule.slice(0, -1))
    return type === rule
  })
}

/** 人类可读的体积，用于「超过 10.0 MB」这类提示。 */
export function formatFileSize(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
  return `${Math.round(bytes / 1024)} KB`
}
