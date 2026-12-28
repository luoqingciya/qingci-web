import { ref, watch, type Ref } from 'vue'
import { useAuthStore } from '../stores/auth'

function preferenceKey(name: string) {
  return 'qingci:admin:' + useAuthStore().user?.id + ':' + name
}

export function removeAdminPreference(name: string) {
  try { localStorage.removeItem(preferenceKey(name)) } catch { /* 隐私模式 */ }
}

/** 只保存界面偏好，不在本机缓存接口返回的管理数据。 */
export function useAdminPreference<T>(name: string, initial: T): Ref<T> {
  const key = preferenceKey(name)
  const state = ref(initial) as Ref<T>
  try {
    const saved = JSON.parse(localStorage.getItem(key) ?? 'null')
    if (saved != null && typeof saved === typeof initial && Array.isArray(saved) === Array.isArray(initial)) state.value = saved
  } catch { /* 隐私模式 */ }
  watch(state, value => {
    try { localStorage.setItem(key, JSON.stringify(value)) } catch { /* 仅本次会话生效 */ }
  }, { deep: true, flush: 'sync' })
  return state
}
