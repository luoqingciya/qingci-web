import { computed, onScopeDispose, ref, shallowRef } from 'vue'
import {
  fetchProxyRules, fetchSslOverview, fetchSslRuntimeConfig,
  type ProxyRule, type SslOverview, type SslRuntimeConfig,
} from '../../api/ssl'
import { useToast } from '../../composables/useToast'

/** 列表操作可以并行完成。较早的响应不能覆盖最新状态或提前解除加载提示。 */
export function useCertificateData() {
  const toast = useToast()
  const overview = shallowRef<SslOverview | null>(null)
  const runtime = shallowRef<SslRuntimeConfig | null>(null)
  const rules = shallowRef<ProxyRule[]>([])
  const error = ref('')
  const pending = ref(false)
  let request: AbortController | undefined
  let proxies: AbortController | undefined
  let config: AbortController | undefined
  let disposed = false
  onScopeDispose(() => {
    disposed = true
    request?.abort()
    proxies?.abort()
    config?.abort()
  })

  async function load() {
    if (disposed) return
    request?.abort()
    request = new AbortController()
    const { signal } = request
    pending.value = true
    error.value = ''
    try {
      const data = await fetchSslOverview(signal)
      if (!signal.aborted) overview.value = data
    } catch (err) {
      if (signal.aborted) return
      const msg = err instanceof Error ? err.message : '加载 SSL 概览失败'
      if (overview.value) toast.error(msg)
      else error.value = msg
    } finally {
      if (!signal.aborted) {
        request = undefined
        pending.value = false
      }
    }
  }

  async function loadProxyRules() {
    if (disposed) return
    proxies?.abort()
    proxies = new AbortController()
    const { signal } = proxies
    try {
      const result = await fetchProxyRules(signal)
      if (!signal.aborted) rules.value = result
    } catch (err) {
      if (!signal.aborted) toast.error(err instanceof Error ? err.message : '加载反向代理规则失败')
    }
  }

  // 全页刷新也刷新代理列表。已加载的运行配置可能正在编辑，保留草稿。
  function refresh() {
    if (disposed) return
    void load()
    void loadProxyRules()
    if (!runtime.value && !config) {
      config = new AbortController()
      void fetchSslRuntimeConfig(config.signal).then(cfg => {
        if (!disposed && !runtime.value) runtime.value = cfg
      }).catch(() => { /* 运行配置不可用时仍可管理证书。 */ }).finally(() => { config = undefined })
    }
  }

  return {
    overview, rules, runtime, error, load, refresh, loadProxyRules,
    loading: computed(() => pending.value && !overview.value),
    refreshing: computed(() => pending.value && !!overview.value),
  }
}
