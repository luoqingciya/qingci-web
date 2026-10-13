/**
 * 考生端防作弊约束（规划书 11.10）。
 *
 * 在既有的「切屏检测 + 随机抓拍 + IP/指纹」之外补三件事：
 * 1. **请求全屏**——失败或用户退出都不阻断答题，只上报；
 * 2. **拦截复制 / 粘贴 / 剪切 / 右键**——阻止默认行为并上报；
 * 3. **同 token 多开检测**——用 BroadcastChannel 互相发现，只提示不阻断。
 *
 * 设计原则：**这些信号只上报、不自动判违规**。全屏被系统弹窗顶掉、考生需要
 * 复制题干到草稿纸这类情况都真实存在，是否处置应由监考人看上下文决定；
 * 前端一刀切地把人踢出去，误伤成本远高于收益。
 *
 * 上报走 `useProctor` 的 `reportViolation`，不自己发请求——事件队列、立即投递、
 * 断网重试这些逻辑集中在一处，免得两条链路行为不一致。
 */
import { onUnmounted, ref, type Ref } from 'vue'

import { PROCTOR_EVENT, type ProctorEventType } from '../api/types'

/** 需要拦截的剪贴板 / 右键事件。 */
export const BLOCKED_EVENTS = ['copy', 'paste', 'cut', 'contextmenu'] as const
export type BlockedEvent = (typeof BLOCKED_EVENTS)[number]

/**
 * 判断一次按键是否为「粘贴」组合键（Ctrl+V / ⌘+V）。
 *
 * 单独判按键是因为：某些浏览器 / 输入法下 `paste` 事件拿不到可靠的来源信息，
 * 而组合键能在 keydown 阶段就拦住，且可以顺带区分「键盘粘贴」与「菜单粘贴」。
 */
export function isPasteShortcut(event: {
  key: string
  ctrlKey: boolean
  metaKey: boolean
}): boolean {
  return (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'v'
}

export interface UseExamGuardOptions {
  /** 考试 token，用于给多开检测的频道命名（不同考试互不干扰）。 */
  token: string
  /** 是否启用。刷题模式不启用——那里没有监考语义。 */
  enabled: () => boolean
  /** 上报违规事件，通常直接传 `proctor.reportViolation`。 */
  report: (eventType: ProctorEventType, payload?: Record<string, unknown>) => void
}

export interface UseExamGuardReturn {
  /** 当前是否处于全屏。 */
  fullscreen: Ref<boolean>
  /** 是否发现同一 token 的另一个标签页。 */
  duplicateTab: Ref<boolean>
  /** 请求进入全屏；不支持或被拒绝时静默降级，不抛错、不阻断。 */
  requestFullscreen: () => Promise<void>
  /** 停止监听并释放 BroadcastChannel。 */
  stop: () => void
}

export function useExamGuard(options: UseExamGuardOptions): UseExamGuardReturn {
  const fullscreen = ref(false)
  const duplicateTab = ref(false)

  // 只有「我们请求过全屏」之后发生的退出才值得上报——否则页面一加载就会
  // 因为 fullscreenElement 为空而误报一次。
  let fullscreenRequested = false
  let stopped = false

  const instanceId =
    typeof crypto !== 'undefined' && 'randomUUID' in crypto
      ? crypto.randomUUID()
      : String(Math.random()).slice(2)

  function active(): boolean {
    return !stopped && options.enabled()
  }

  // ---------------- 全屏 ----------------

  function onFullscreenChange(): void {
    const isFullscreen = Boolean(
      typeof document !== 'undefined' && document.fullscreenElement,
    )
    fullscreen.value = isFullscreen
    if (!isFullscreen && fullscreenRequested && active()) {
      options.report(PROCTOR_EVENT.FULLSCREEN_EXIT)
    }
  }

  async function requestFullscreen(): Promise<void> {
    if (!active()) return
    const element = typeof document === 'undefined' ? null : document.documentElement
    if (!element?.requestFullscreen) return // 浏览器不支持：降级，不阻断
    try {
      await element.requestFullscreen()
      fullscreenRequested = true
    } catch {
      // 用户拒绝或浏览器策略拒绝（比如非用户手势触发）：静默降级。
      // 全屏是「尽量争取」的约束，不是答题的前提条件。
    }
  }

  // ---------------- 剪贴板 / 右键 ----------------

  function onBlocked(event: Event): void {
    if (!active()) return
    event.preventDefault()
    options.report(PROCTOR_EVENT.PASTE_BLOCKED, { action: event.type })
  }

  function onKeydown(event: KeyboardEvent): void {
    if (!active()) return
    if (isPasteShortcut(event)) {
      event.preventDefault()
      options.report(PROCTOR_EVENT.PASTE_BLOCKED, { action: 'keydown_paste' })
    }
  }

  // ---------------- 同 token 多开 ----------------

  let channel: BroadcastChannel | null = null

  function openChannel(): void {
    if (typeof BroadcastChannel === 'undefined') return // 老浏览器降级
    try {
      channel = new BroadcastChannel(`qingci-exam-${options.token}`)
    } catch {
      return
    }
    channel.onmessage = (event: MessageEvent) => {
      const data = event.data as { id?: string } | null
      if (!data?.id || data.id === instanceId) return
      // 只提示、不阻断：另一页可能是考生误开，也可能是网络卡顿后的重连
      duplicateTab.value = true
      if (active()) {
        options.report(PROCTOR_EVENT.DUPLICATE_TAB, { other: data.id })
      }
    }
    // 打个招呼：已在页面的那一个收到后会回敬，双方都能立刻发现彼此
    channel.postMessage({ id: instanceId })
  }

  if (typeof document !== 'undefined') {
    document.addEventListener('fullscreenchange', onFullscreenChange)
    for (const name of BLOCKED_EVENTS) {
      document.addEventListener(name, onBlocked, true)
    }
    document.addEventListener('keydown', onKeydown, true)
    openChannel()
  }

  function stop(): void {
    if (stopped) return
    stopped = true
    if (typeof document !== 'undefined') {
      document.removeEventListener('fullscreenchange', onFullscreenChange)
      for (const name of BLOCKED_EVENTS) {
        document.removeEventListener(name, onBlocked, true)
      }
      document.removeEventListener('keydown', onKeydown, true)
    }
    channel?.close()
    channel = null
  }

  onUnmounted(stop)

  return { fullscreen, duplicateTab, requestFullscreen, stop }
}
