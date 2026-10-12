/** 生活分享 API（规划书第九章）。 */
import { http } from './client'
import type { ListQuery, Paged, Share, ShareWritePayload } from './types'

function toParams(query: ListQuery): Record<string, unknown> {
  return Object.fromEntries(
    Object.entries(query).filter(
      ([, value]) => value !== undefined && value !== null && value !== '',
    ),
  )
}

/** 公开时间线。分享没有草稿态，后台管理界面也复用这个接口。 */
export function fetchShares(query: ListQuery = {}): Promise<Paged<Share>> {
  return http.get<Paged<Share>>('/share/shares', { params: toParams(query) })
}

export function fetchShare(id: number): Promise<Share> {
  return http.get<Share>(`/share/shares/${id}`)
}

export function createShare(payload: ShareWritePayload): Promise<Share> {
  return http.post<Share>('/share/admin/shares', payload)
}

export function updateShare(
  id: number,
  payload: ShareWritePayload,
): Promise<Share> {
  return http.patch<Share>(`/share/admin/shares/${id}`, payload)
}

export function deleteShare(id: number): Promise<null> {
  return http.delete<null>(`/share/admin/shares/${id}`)
}
