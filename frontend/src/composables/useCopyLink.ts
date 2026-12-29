import { onScopeDispose, ref, watch } from 'vue'

/** 地址变化（例如重新生成考试令牌）后，旧的复制结果不得显示在新链接上。 */
export function useCopyLink(url: () => string) {
  const state = ref<'idle' | 'copying' | 'copied' | 'manual'>('idle')
  let timer: ReturnType<typeof setTimeout> | undefined
  let revision = 0

  function reset() {
    revision++
    clearTimeout(timer)
    state.value = 'idle'
  }

  async function copy() {
    const value = url()
    if (!value || state.value === 'copying') return
    clearTimeout(timer)
    const current = ++revision
    state.value = 'copying'
    try {
      await navigator.clipboard.writeText(value)
      if (current !== revision) return
      state.value = 'copied'
      timer = setTimeout(reset, 1800)
    } catch {
      if (current === revision) state.value = 'manual'
    }
  }

  watch(url, reset, { flush: 'sync' })
  onScopeDispose(reset)
  return { state, copy, reset }
}
