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
 *
 * ## 撤销（2026-11 交互改造新增）
 *
 * `success()` 可以携带一个 `action`（目前只有「撤销」在用）：
 * 删除类操作先在**本地**移除、Toast 给一个撤销按钮，倒计时结束才真正调 API。
 * 这把「删错了」的代价从「找后端恢复」降为「点一下按钮」。
 * 撤销类 Toast 用 6 秒——2600ms 的默认时长不够读完「已删除」再反应过来。
 */

import { readonly, ref } from 'vue'

export type ToastTone = 'success' | 'error'

export interface ToastAction {
  label: string
  /** 点击后执行；执行完 Toast 自行关闭，不需要调用方再管。 */
  handler: () => void
}

interface ToastOptions {
  action?: ToastAction
  duration?: number
  onExpire?: () => void
}

export interface ToastItem extends ToastOptions {
  id: number
  tone: ToastTone
  message: string
}

/** 同时最多显示几条 —— 再多会把屏幕糊住，旧的自然被挤掉。 */
const MAX_VISIBLE = 3
/**
 * 带「撤销」的提示最多保留几条。
 *
 * 这类提示背后是一个**已经发出、几秒后就会真正执行**的删除。把它挤掉不是
 * 「少看一条消息」，而是悄悄剥夺了用户最后一次反悔的机会——连删四条时
 * 原来第一条的撤销按钮就这样消失了，删除却照样执行。
 * 所以溢出时优先挤掉纯告知类的提示，可撤销的允许超出，只留一个硬上限兜底。
 */
const MAX_ACTIONABLE = 6

/**
 * 裁剪队列：先挤掉没有 action 的旧提示，可撤销的尽量保留。
 *
 * 全是可撤销提示时只能按硬上限丢最旧的——这是两害相权：屏幕被糊住
 * 与「撤销入口消失」，后者更难被发现，所以上限放得比 MAX_VISIBLE 宽。
 */
function trim(list: ToastItem[]): ToastItem[] {
  if (list.length <= MAX_VISIBLE) return list
  const overflow = list.length - MAX_VISIBLE
  const kept: typeof list = []
  let dropped = 0
  for (const item of list) {
    if (dropped < overflow && !item.action) {
      dropped += 1
      continue
    }
    kept.push(item)
  }
  return kept.length > MAX_ACTIONABLE ? kept.slice(-MAX_ACTIONABLE) : kept
}


/** 自动消失时间。错误多留一会儿，因为用户可能需要读完才知道怎么办。 */
export const TOAST_DURATION: Record<ToastTone, number> = {
  success: 2600,
  error: 4200,
}

const items = ref<ToastItem[]>([])
let nextId = 1

/** 当前待展示的提示（供 `ToastHost` 渲染）。 */
export const activeToasts = readonly(items)

// 可撤销的删除排队等到有展示空间再开始计时，避免入口被挤掉后静默删除。
const waiting: ToastItem[] = []
const clocks = new Map<number, {
  timer?: ReturnType<typeof setTimeout>
  remaining: number
  started: number
  pauses: Set<string>
}>()

function start(item: ToastItem) {
  const clock = clocks.get(item.id)!
  clock.started = Date.now()
  clock.timer = setTimeout(() => {
    dismissToast(item.id)
    item.onExpire?.()
  }, clock.remaining)
}

export function pauseToast(id: number, reason: 'hover' | 'focus', pause: boolean) {
  const clock = clocks.get(id)
  if (!clock) return
  if (pause) {
    if (!clock.pauses.size) {
      clearTimeout(clock.timer)
      clock.remaining = Math.max(0, clock.remaining - (Date.now() - clock.started))
    }
    clock.pauses.add(reason)
  } else if (clock.pauses.delete(reason) && !clock.pauses.size) {
    start(items.value.find(item => item.id === id)!)
  }
}

function stop(id: number) {
  clearTimeout(clocks.get(id)?.timer)
  clocks.delete(id)
}

export function dismissToast(id: number): void {
  stop(id)
  items.value = items.value.filter(item => item.id !== id)
  if (waiting.length && items.value.length < MAX_ACTIONABLE) show(waiting.shift()!)
}

function show(item: ToastItem) {
  const next = trim([...items.value, item])
  for (const old of items.value) {
    if (!next.includes(old)) stop(old.id)
  }
  items.value = next
  if (!next.includes(item)) return
  clocks.set(item.id, {
    remaining: item.duration ?? TOAST_DURATION[item.tone],
    started: 0,
    pauses: new Set(),
  })
  start(item)
}

function push(
  tone: ToastTone,
  message: string,
  options?: ToastOptions,
): number {
  const id = nextId++
  const item = { id, tone, message, ...options }
  if (item.action && items.value.length >= MAX_ACTIONABLE && items.value[0]?.onExpire) {
    waiting.push(item)
  } else {
    show(item)
  }
  return id
}

export function notifyAssetFailure(): void {
  const message = '页面资源加载失败。请先保存未提交的内容，再刷新页面。'
  if (items.value.some(item => item.message === message) || waiting.some(item => item.message === message)) return
  push('error', message, {
    duration: 12_000,
    action: { label: '刷新', handler: () => window.location.reload() },
  })
}

export function useToast() {
  return {
    /** 操作成功。携带 `action` 时用于「删除撤销」这类可反悔的操作。 */
    success: (
      message: string,
      options?: ToastOptions,
    ): number => push('success', message, options),
    /** 操作失败。 */
    error: (message: string): number => push('error', message),
  }
}
