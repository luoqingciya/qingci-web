import { nextTick, reactive, ref } from 'vue'
import { useToast } from '../../composables/useToast'

/** 表单仅在打开期间挂载。较慢的请求结束时，不关闭用户重新打开的弹窗。 */
export function useCertDialog(onSaved: () => void, reset?: () => void) {
  const toast = useToast()
  const modal = ref<HTMLDialogElement>()
  const visible = ref(false)
  const saving = ref(false)

  async function show() {
    visible.value = true
    await nextTick()
    modal.value?.showModal()
  }

  function onClose() {
    if (modal.value?.open) return
    visible.value = false
    reset?.()
  }

  async function save(action: () => Promise<string>, fallback: string) {
    if (saving.value) return
    saving.value = true
    const current = modal.value
    try {
      const message = await action()
      toast.success(message)
      current?.close()
      onSaved()
    } catch (err) {
      toast.error(err instanceof Error ? err.message : fallback)
    } finally {
      saving.value = false
    }
  }

  return { modal, visible, show, onClose, saving, save }
}

/** 签发、部署、验证失败也会更新服务端状态，完成后均需刷新。 */
export function useRecordAction<T extends { id: number }>(
  action: (record: T) => Promise<string>, fallback: string, reload: () => Promise<void>,
) {
  const toast = useToast()
  const pending = reactive(new Set<number>())
  async function run(item: T) {
    if (pending.has(item.id)) return
    pending.add(item.id)
    try {
      try {
        toast.success(await action(item))
      } catch (err) {
        toast.error(err instanceof Error ? err.message : fallback)
      }
      await reload()
    } finally {
      pending.delete(item.id)
    }
  }
  return { pending, run }
}
