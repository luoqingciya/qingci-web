import { watch, type Ref } from 'vue'
import { onBeforeRouteLeave, onBeforeRouteUpdate } from 'vue-router'
import { useDialog } from './useDialog'

/** 仅对有草稿的表单注册离开保护。切换会卸载表单的页签也需要确认。 */
export function useFormGuard(changed: Readonly<Ref<boolean>>, saving: Readonly<Ref<boolean>>, unmountOnTab = false) {
  const dialog = useDialog()
  const prevent = (event: BeforeUnloadEvent) => {
    event.preventDefault()
    event.returnValue = true
  }
  watch(() => changed.value || saving.value, (active, _, cleanup) => {
    if (!active) return
    window.addEventListener('beforeunload', prevent)
    cleanup(() => window.removeEventListener('beforeunload', prevent))
  }, { immediate: true })
  function leave() {
    if (saving.value) return false
    return !changed.value || dialog.confirm({
      title: '放弃未保存的修改？', message: '离开后将丢失当前修改。', confirmText: '放弃修改', tone: 'danger',
    })
  }
  onBeforeRouteLeave(leave)
  if (unmountOnTab) onBeforeRouteUpdate((to, from) => to.query.tab === from.query.tab || leave())
}
