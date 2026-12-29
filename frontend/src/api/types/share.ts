import type { ListQuery } from './common'

export interface ShareListQuery extends ListQuery {
  mood?: string
}

export interface Share {
  id: number
  content: string
  images: string[]
  mood: string | null
  created_at: string | null
}

export interface ShareWritePayload {
  content?: string
  images?: string[]
  mood?: string | null
}
