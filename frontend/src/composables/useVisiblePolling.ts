import { getCurrentInstance, onActivated, onDeactivated, onScopeDispose, ref, watch, type Ref } from 'vue'

type Trigger = 'resume' | 'tick' | 'manual'

/** 轮询与手动刷新共用一个请求槽。慢请求跨过的周期直接跳过，恢复时只补采一次。 */
export function useVisiblePolling(
  enabled: Readonly<Ref<boolean>>,
  interval: number,
  poll: (signal: AbortSignal, trigger: Trigger) => void | Promise<void>,
) {
  const lifetime = new AbortController()
  const pending = ref(false)
  let timer: number | undefined
  let active = true
  let running: AbortController | undefined
  let queued: Trigger | undefined
  let manualPending = false

  function run(trigger: Trigger) {
    if (!active || lifetime.signal.aborted || document.hidden) return
    if (running) {
      // 即便底层传输不支持取消，也等旧请求结束后再取最新状态。
      if (running.signal.aborted && trigger !== 'tick') queued = trigger
      return
    }
    const controller = new AbortController()
    running = controller
    manualPending = trigger === 'manual'
    pending.value = true
    function finish() {
      running = undefined
      if (lifetime.signal.aborted) return
      if (!controller.signal.aborted) manualPending = false
      pending.value = false
      const next = queued
      queued = undefined
      if (next) run(next)
    }
    try {
      const result = poll(controller.signal, trigger)
      if (result) void result.then(finish, finish)
      else finish()
    } catch (error) {
      finish()
      throw error
    }
  }

  function stop() {
    window.clearInterval(timer)
    timer = undefined
    queued = undefined
    running?.abort()
    pending.value = false
  }

  function sync() {
    if (!active || document.hidden) {
      stop()
      return
    }
    if (!enabled.value) {
      if (timer !== undefined) {
        manualPending = false
        stop()
      } else if (manualPending) {
        run('manual')
      }
      return
    }
    if (timer !== undefined) return
    timer = window.setInterval(() => run('tick'), interval)
    run('resume')
  }

  if (getCurrentInstance()) {
    onActivated(() => { active = true; sync() })
    onDeactivated(() => { active = false; stop() })
  }
  document.addEventListener('visibilitychange', sync)
  onScopeDispose(() => {
    lifetime.abort()
    stop()
    document.removeEventListener('visibilitychange', sync)
  })
  watch(enabled, sync, { immediate: true, flush: 'sync' })

  // 暂停自动刷新仍允许手动查询。日志页在后台打开时，首次查询延至可见时执行。
  function refresh() {
    if (!active || document.hidden) manualPending = true
    else run('manual')
  }
  function restart() {
    running?.abort()
    refresh()
  }

  return { pending, refresh, restart, lifetime: lifetime.signal }
}
