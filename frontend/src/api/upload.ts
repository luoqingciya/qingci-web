/** 统一上传（规划书 3.4）。 */
import { http, LONG_TIMEOUT_MS } from './client'
import type { UploadResult } from './types/common'

export type UploadScene =
  | 'blog_cover'
  | 'blog_image'
  | 'share_image'
  | 'beian_icon'
  | 'site_background'
  | 'site_icon'

export function uploadFile(file: File, scene: UploadScene): Promise<UploadResult> {
  const form = new FormData()
  form.append('file', file)
  form.append('scene', scene)
  // 不要手动设置 Content-Type：必须让浏览器自行补上 multipart boundary
  // 大图 + 服务端重编码（WebP/GIF）可能远超 15 秒，用长超时
  return http.post<UploadResult>('/upload', form, { timeout: LONG_TIMEOUT_MS })
}
