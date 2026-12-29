import { ref, shallowRef, watch } from 'vue'
import { fetchCronLogs, type CronLog } from '../../api/platform'
import type { ScheduledHttpJob } from '../../api/system'

/** 只在切换任务、执行状态变化或手动重读时取日志，避免每一轮列表刷新都重新取详情。 */
export function useCronLogs(selected: () => Pick<ScheduledHttpJob, 'id' | 'last_run_at' | 'last_status' | 'running'> | undefined) {
  const logs = shallowRef<CronLog[]>([])
  const error = ref('')
  const loading = ref(false)
  const revision = ref(0)
  function reload() { revision.value++ }

  watch([
    () => selected()?.id, () => selected()?.last_run_at,
    () => selected()?.last_status, () => selected()?.running, revision,
  ], async ([id], _, onCleanup) => {
    logs.value = []
    error.value = ''
    loading.value = id !== undefined
    if (id === undefined) return
    const controller = new AbortController()
    onCleanup(() => controller.abort())
    try {
      const entries = await fetchCronLogs(id, controller.signal)
      if (!controller.signal.aborted) logs.value = entries
    } catch (err) {
      if (!controller.signal.aborted) error.value = err instanceof Error ? err.message : '读取 HTTP 任务记录失败'
    } finally {
      if (!controller.signal.aborted) loading.value = false
    }
  })

  return { logs, error, loading, reload }
}
