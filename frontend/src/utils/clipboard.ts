/**
 * 剪贴板相关的纯函数。
 *
 * 抽出来是为了可测：`ClipboardEvent` 在单测里不好造（项目的前端单测刻意不引入
 * DOM 环境），但「从一堆文件里挑出图片」这段判断逻辑本身与 DOM 无关。
 */

/** 判断一个文件是不是图片（按 MIME 类型，不靠扩展名）。 */
export function isImageFile(file: { type: string }): boolean {
  return file.type.startsWith('image/')
}

/**
 * 从剪贴板或拖拽的 FileList 里挑出图片文件。
 *
 * **只挑图片**：粘贴纯文本时 `clipboardData.files` 是空的，直接返回空数组让调用方
 * 放行——编辑器要能正常粘贴文字。而粘贴一张截图时 `files` 里有图、`getData('text')`
 * 通常为空，调用方据此拦截默认行为。
 */
export function pickImageFiles(files: FileList | File[] | null | undefined): File[] {
  if (!files) return []
  return Array.from(files).filter(isImageFile)
}
