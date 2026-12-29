import { onScopeDispose, ref, shallowRef, watch } from 'vue'
import type { SftpClientApi, SftpEntry } from './sftpClient'

/** 同一连接可以同时请求多个目录，只有最后一次导航能更新当前路径及错误。 */
export function useSftpDirectory(client: () => SftpClientApi | null) {
  const currentPath = ref('.')
  const pathInput = ref('.')
  const entries = shallowRef<SftpEntry[]>([])
  const loading = ref(false)
  const error = ref('')
  let sequence = 0
  let destination: string | undefined
  let disposed = false

  const isCurrent = (api: SftpClientApi) => !disposed && api === client()

  async function navigate(target: string) {
    const api = client()
    if (disposed || !api) return
    const request = ++sequence
    destination = target
    loading.value = true
    error.value = ''
    try {
      const result = await api.list(target)
      if (request !== sequence) return
      currentPath.value = result.path
      pathInput.value = result.path
      entries.value = result.entries
    } catch (err) {
      if (request === sequence) error.value = err instanceof Error ? err.message : '读取目录失败'
    } finally {
      if (request === sequence) {
        destination = undefined
        loading.value = false
      }
    }
  }

  // 操作完成后只刷新原目录。跨目录导航尚在途中时，不能用刷新覆盖用户选择。
  function refreshAfterChange(api: SftpClientApi, directory: string) {
    if (!isCurrent(api) || currentPath.value !== directory) return
    if (destination !== undefined && destination !== directory) return
    return navigate(directory)
  }

  watch(client, api => {
    sequence++
    destination = undefined
    currentPath.value = pathInput.value = '.'
    entries.value = []
    error.value = ''
    loading.value = false
    if (api) void navigate('.')
  }, { immediate: true, flush: 'sync' })
  onScopeDispose(() => {
    disposed = true
    sequence++
  })

  return { currentPath, pathInput, entries, loading, error, navigate, isCurrent, refreshAfterChange }
}
