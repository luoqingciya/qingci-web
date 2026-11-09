/**
 * 延迟删除：让「删除」可以撤销。
 *
 * ## 流程
 *
 * 1. 页面先在**本地**把条目移出列表（乐观 UI，不需要等网络）；
 * 2. 调 `scheduleDelete()`——Toast 给一个撤销按钮，6 秒倒计时；
 * 3. 倒计时内点撤销 → 取消 API 调用，页面重新拉取列表（数据还在服务器上）；
 * 4. 倒计时走完 → 真正调删除 API。
 *
 * ## 为什么是「延迟提交」而不是「删了再恢复」
 *
 * 后端的删除是硬删（没有恢复接口），删完再想撤销就只能重新创建，
 * 而重建拿不回 created_at 这类字段，还会换 id。延迟提交没有这些问题：
 * 撤销时数据从未离开过服务器，「恢复」就是一次普通的列表刷新。
 *
 * 代价是**未提交期间服务器上数据还在**，所以页面的 `load()` 必须
 * 用 `isPending(id)` 把已进入倒计时的条目过滤掉——否则翻页或换筛选后
 * 「已删除」的条目会重新出现。
 *
 * 倒计时挂在 `window` 上而非组件作用域：用户在 6 秒内离开页面，
 * 删除仍应完成；只有关闭整个标签页才会丢失这次删除（数据还在，无害）。
 */
import { useToast } from './useToast'

const UNDO_WINDOW_MS = 6000

export interface DelayedDeleteHooks {
  /** Toast 主文案，如「已删除《xxx》」。 */
  label: string
  /** 撤销：取消删除后恢复视图（通常是重新 load）。 */
  onUndo: () => void
  /** 删除 API 真正成功后的收尾（校正 total 等），可选。 */
  onDone?: () => void
  /** 删除 API 失败：恢复视图并提示。 */
  onFail: () => void
}

export function useDelayedDelete(removeApi: (id: number) => Promise<unknown>) {
  /** 已进入倒计时、但 API 还没真正执行的条目。页面 load() 据此过滤。 */
  const pending = new Map<number, number>()
  const toast = useToast()

  function isPending(id: number): boolean {
    return pending.has(id)
  }

  function cancel(id: number): void {
    const timer = pending.get(id)
    if (timer !== undefined) {
      window.clearTimeout(timer)
      pending.delete(id)
    }
  }

  /**
   * 页面在调用前必须已把条目从本地列表移除。
   * `onUndo` / `onFail` 里页面负责把视图恢复一致（通常是重新 load）。
   */
  function scheduleDelete(id: number, hooks: DelayedDeleteHooks): void {
    const timer = window.setTimeout(() => {
      pending.delete(id)
      void removeApi(id)
        .then(() => hooks.onDone?.())
        .catch(() => {
          toast.error('删除失败，条目已恢复')
          hooks.onFail()
        })
    }, UNDO_WINDOW_MS)
    pending.set(id, timer)

    toast.success(hooks.label, {
      duration: UNDO_WINDOW_MS,
      action: {
        label: '撤销',
        handler: () => {
          cancel(id)
          hooks.onUndo()
        },
      },
    })
  }

  return { isPending, scheduleDelete }
}
