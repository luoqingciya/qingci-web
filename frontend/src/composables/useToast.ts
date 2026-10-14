/**
 * 全局浮层提示（toast）。
 *
 * 为什么不用页面里的 `<p class="ok">`：那种写法会**挤动下方布局** —— 提示出现时
 * 内容整体下移、消失时又跳回去，在列表页尤其明显（刚删掉一行、下面所有行都动一下）。
 * 浮层不参与文档流，不改变任何已有元素的位置。
 *
 * 与 `useDialog` 的分工：
 * - `useDialog`：需要用户**做决定**的（确认/输入），阻断式；
 * - `useToast`：只是**告知结果**的（已保存/失败了），不阻断、自动消失。
 */

import { readonly, ref } from 'vue'

export type ToastTone = 'success' | 'error'

export interface ToastItem {
  id: number
  tone: ToastTone
  message: string
}

/** 同时最多显示几条 —— 再多会把屏幕糊住，旧的自然被挤掉。 */
const MAX_VISIBLE = 3

/** 自动消失时间。错误多留一会儿，因为用户可能需要读完才知道怎么办。 */
export const TOAST_DURATION: Record<ToastTone, number> = {
  success: 2600,
  error: 4200,
}

const items = ref<ToastItem[]>([])
let nextId = 1

/** 当前待展示的提示（供 `ToastHost` 渲染）。 */
export const activeToasts = readonly(items)

/** 关掉一条（`ToastHost` 在倒计时结束或用户点关闭时调用）。 */
export function dismissToast(id: number): void {
  items.value = items.value.filter((item) => item.id !== id)
}

function push(tone: ToastTone, message: string): number {
  const id = nextId++
  const next = [...items.value, { id, tone, message }]
  items.value = next.length > MAX_VISIBLE ? next.slice(-MAX_VISIBLE) : next
  return id
}

export function useToast() {
  return {
    /** 操作成功。 */
    success: (message: string): number => push('success', message),
    /** 操作失败。 */
    error: (message: string): number => push('error', message),
  }
}
