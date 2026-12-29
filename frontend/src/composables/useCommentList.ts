import { onScopeDispose, ref, shallowRef } from 'vue'
import type { Paged } from '../api/types'

export function useCommentList<T>(fetchPage: (page: number, signal: AbortSignal) => Promise<Paged<T>>) {
  const page = ref(1)
  const total = ref(0)
  const pages = ref(1)
  const items = shallowRef<T[]>([])
  const error = ref('')
  const loading = ref(true)
  let request: AbortController | undefined

  async function load(target = 1): Promise<void> {
    request?.abort()
    request = new AbortController()
    const { signal } = request
    error.value = ''
    loading.value = true
    items.value = []
    page.value = target
    try {
      const result = await fetchPage(target, signal)
      if (signal.aborted) return
      total.value = result.total
      pages.value = Math.max(1, Math.ceil(result.total / result.page_size))
      if (target > pages.value) return load(pages.value)
      items.value = result.items
    } catch {
      if (!signal.aborted) error.value = '留言加载失败，请重试'
    } finally {
      if (!signal.aborted) loading.value = false
    }
  }
  onScopeDispose(() => request?.abort())
  return { page, total, pages, items, error, loading, load }
}
