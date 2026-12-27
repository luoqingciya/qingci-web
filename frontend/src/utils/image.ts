/**
 * 站内图片的响应式处理。
 *
 * 上传时后端为 `thumbnail=True` 的场景（`blog_image` / `share_image` 等）会额外写出
 * `xxx_thumb.webp`（长边 400，见后端 `scenes.THUMBNAIL_MAX_EDGE`），但各处拿到的都只是
 * 主图 URL。这里集中处理「由主图推导缩略图」，避免每处各写一遍后缀规则——
 * 博客正文与分享时间线都依赖它。
 */

/** 缩略图长边（与后端 `THUMBNAIL_MAX_EDGE` 保持一致）。 */
export const THUMBNAIL_MAX_EDGE = 400

/**
 * 主图 URL → 缩略图 URL；不是站内 WebP（外链、GIF 等）返回 `null`。
 *
 * 返回 `null` 表示「这张图没有缩略图可用」，调用方应回退到原图。
 */
export function thumbUrlOf(src: string): string | null {
  if (!src.startsWith('/uploads/') || !src.endsWith('.webp')) return null
  return src.replace(/\.webp$/, '_thumb.webp')
}

/**
 * 由主图 URL 推导 `srcset`；不是站内 WebP 返回 `null`。
 *
 * `w` 描述符是**提示**而非精确值：浏览器按 `sizes` 算出所需宽度，再选最接近的候选。
 * 所以即使把原图写成 1600w 而它实际是 1200w，小屏仍会选缩略图、大屏仍会选原图
 * ——选择结果不受影响，不必为拿真实尺寸再请求一次。
 */
export function buildImageSrcset(src: string): string | null {
  const thumb = thumbUrlOf(src)
  return thumb ? `${thumb} ${THUMBNAIL_MAX_EDGE}w, ${src} 1600w` : null
}

/** 首页只预取将要轮播的下一张。保留实际刚切走的图层，用于跨张选择时淡出。 */
export function heroImageIndexes(count: number, current: number, previous: number, autoplay: boolean) {
  const indexes = new Set<number>()
  if (count > 0) indexes.add(current)
  if (previous >= 0 && previous < count) indexes.add(previous)
  if (autoplay && count > 1) indexes.add((current + 1) % count)
  return indexes
}
