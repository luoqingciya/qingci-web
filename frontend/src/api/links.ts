import { http } from './client'
import type { SharingDefaults } from './types/home'

export interface Alias {
  id: number
  old: string
  slug: string
  title: string
  created_at: string
  active: boolean
}
export type Outcome = 'visit' | 'preview' | 'limit' | 'expired' | 'disabled'
export interface Stats {
  today: string
  rows: [day: string, outcome: Outcome, source: string, hits: number][]
  top: [code: string, visits: number, rejected: number][]
}
const root = '/links/admin/'
export const fetchAliases = (before?: number) =>
  http.get<{ items: Alias[]; more: boolean }>(root + 'history', { params: { before } })
export const fetchLinkStats = (code?: string) => http.get<Stats>(root + 'stats', { params: { code } })
export const fetchSharing = () => http.get<SharingDefaults>(root + 'sharing')
export const saveSharing = (data: SharingDefaults) => http.put<SharingDefaults>(root + 'sharing', data)
export const checkLinks = (slug: string, urls: string[], signal: AbortSignal) =>
  http.post<string[]>(root + 'check', { slug, urls }, { signal })
