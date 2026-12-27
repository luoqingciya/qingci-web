import { onScopeDispose, watch, type Ref } from 'vue'

/** 只在可见且启用的页面轮询。切回页面时立即更新，离开后不等待在途请求。 */
export function useVisiblePolling(enabled: Ref<boolean>, interval: number, refresh: () => void) {
  let timer: number | undefined
  function stop() {
    window.clearInterval(timer)
    timer = undefined
  }
  function sync() {
    stop()
    if (!enabled.value || document.hidden) return
    timer = window.setInterval(refresh, interval)
    refresh()
  }
  document.addEventListener('visibilitychange', sync)
  onScopeDispose(() => {
    stop()
    document.removeEventListener('visibilitychange', sync)
  })
  watch(enabled, sync, { immediate: true })
}
