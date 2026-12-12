/**
 * 防作弊监控（规划书 11.5 / 11.6）。
 *
 * 一个 composable 管三件事，因为它们共享同一条「答卷凭证」生命周期：
 *
 * 1. **环境采集**——进入考试时上报一次，含 UA 解析结果、屏幕、时区与设备指纹；
 * 2. **切屏检测**——`visibilitychange` / `blur` 立刻用 `sendBeacon` 上报，
 *    因为普通 `fetch` 在页面被切走时会被浏览器取消；
 * 3. **屏幕抓拍**——`getDisplayMedia` 取流后按随机间隔截帧，
 *    canvas 缩到 640×360、JPEG 质量 0.5，超 30KB 由后端降质重编码。
 *
 * 全部上报都**不阻断答题**：失败只记在 `lastError` 里，考生界面不弹错。
 * 监考数据丢失是遗憾，让考生答不完卷是事故。
 */
import { onUnmounted, ref, type Ref } from 'vue'
import { UAParser } from 'ua-parser-js'

import { ApiError, NETWORK_ERROR_CODE } from '../api/client'
import { reportClientInfo, reportProctorEvents, uploadProctorSnapshot } from '../api/exam'
import {
  PROCTOR_EVENT,
  type ClientInfoPayload,
  type ProctorEventPayload,
  type ProctorEventType,
  type ScreenShareState,
} from '../api/types'
import { collectDeviceFingerprint } from '../utils/fingerprint'

/** 心跳间隔（规划书 11.5）。后端按 3 次未报判定离线，两边必须一致。 */
export const HEARTBEAT_INTERVAL_MS = 15_000
/** 首次抓拍延迟。 */
export const FIRST_SNAPSHOT_DELAY_MS = 30_000
/** 随机抓拍间隔下限。 */
export const SNAPSHOT_MIN_INTERVAL_MS = 60_000
/** 随机抓拍间隔上限。 */
export const SNAPSHOT_MAX_INTERVAL_MS = 180_000
/** 切屏后补抓延迟。 */
export const TAB_HIDDEN_CAPTURE_DELAY_MS = 3_000
/** 抓拍画布尺寸与编码质量。 */
export const SNAPSHOT_WIDTH = 640
export const SNAPSHOT_HEIGHT = 360
export const SNAPSHOT_JPEG_QUALITY = 0.5
/** 单人单场上限，与后端 `PROCTOR_SNAPSHOT_LIMIT` 一致。 */
export const SNAPSHOT_LIMIT = 30
/** 待上报事件队列上限，防止长期断网时无限增长。 */
export const MAX_QUEUE_SIZE = 200
/** 单次上报上限，与后端 ProctorEventsRequest.events max_length=50 对齐。 */
export const MAX_EVENTS_BATCH = 50

export type SnapshotReason = 'first' | 'interval' | 'tab_hidden'

export interface UseProctorOptions {
  /** 考试 token（URL 里的那一段）。 */
  token: string
  /**
   * 答卷凭证的取值函数。
   *
   * 用函数而不是字符串：本 composable 必须在 setup 阶段同步创建（否则
   * `onUnmounted` 拿不到组件实例），而答卷凭证要等 `start` 接口返回后才有。
   */
  submissionToken: () => string
  /** 当前题号（1 起），由答题面板提供，随心跳上报。 */
  currentQuestionNo: () => number | null
  /**
   * 每次上报成功后回带服务端时间（ISO 8601）。
   *
   * 倒计时必须用它校准：考生设备时钟快几分钟时，纯本地 `Date.now()` 算出的
   * 剩余时间会瞬间归零，进场即被自动交白卷。心跳每 15 秒一次，正好做周期校准。
   */
  onServerTime?: (serverAt: string) => void
}

export interface UseProctorReturn {
  running: Ref<boolean>
  screenShare: Ref<ScreenShareState | null>
  snapshotsUsed: Ref<number>
  tabHiddenCount: Ref<number>
  windowBlurCount: Ref<number>
  clientInfoSent: Ref<boolean>
  lastError: Ref<string | null>
  start: (
    preGrantedStream?: MediaStream | null,
    options?: { alreadyPrompted?: boolean },
  ) => Promise<void>
  /** 停止监听并投递最后一批事件；调用方应先 await 它再交卷。 */
  stop: () => Promise<void>
  /**
   * 只投递待发事件，不停心跳 / 抓拍 / 屏幕共享。
   *
   * 交卷前用它而不是 `stop`：提交失败时考生还停在答题界面，
   * 监考停了就要重新授权共享屏幕——而那个授权必须来自用户手势，回不来。
   */
  flushPending: () => Promise<void>
  /** 屏幕共享被拒/停止后，允许考生重新授权。 */
  requestScreenShare: () => Promise<void>
  /** 上报防作弊约束事件（退出全屏 / 粘贴被拦 / 同 token 多开），立即投递。 */
  reportViolation: (eventType: ProctorEventType, payload?: Record<string, unknown>) => void
}

/** 采集环境信息（规划书 11.6）。UA 可注入，便于单测。 */
export function collectClientInfo(
  submissionToken: string,
  userAgent?: string,
): ClientInfoPayload {
  const ua = userAgent ?? (typeof navigator === 'undefined' ? '' : navigator.userAgent)
  const parsed = new UAParser(ua).getResult()

  const screenSize =
    typeof window !== 'undefined' && window.screen
      ? `${window.screen.width}x${window.screen.height}`
      : null

  let timezone: string | null = null
  try {
    timezone = Intl.DateTimeFormat().resolvedOptions().timeZone || null
  } catch {
    timezone = null
  }

  return {
    submission_token: submissionToken,
    os_name: parsed.os.name ?? null,
    os_version: parsed.os.version ?? null,
    browser_name: parsed.browser.name ?? null,
    browser_version: parsed.browser.version ?? null,
    // ua-parser 对桌面端返回 undefined，按需求表补成 desktop
    device_type: parsed.device.type ?? 'desktop',
    screen: screenSize,
    pixel_ratio:
      typeof window !== 'undefined' && window.devicePixelRatio
        ? Number(window.devicePixelRatio.toFixed(2))
        : null,
    language: typeof navigator === 'undefined' ? null : navigator.language || null,
    timezone,
    fingerprint: safeFingerprint(),
    user_agent: ua || null,
  }
}

function safeFingerprint(): string | null {
  try {
    return collectDeviceFingerprint() || null
  } catch {
    // 指纹只是辅助信号，取不到就不上报
    return null
  }
}

/** 抓拍间隔：60–180 秒之间随机，避免考生摸清节奏。 */
export function nextSnapshotDelay(random: () => number = Math.random): number {
  return (
    SNAPSHOT_MIN_INTERVAL_MS +
    random() * (SNAPSHOT_MAX_INTERVAL_MS - SNAPSHOT_MIN_INTERVAL_MS)
  )
}

/**
 * 计算把 `source` 等比放进 640×360 画布时的绘制矩形。
 *
 * 等比 + 居中留边而不是拉伸：拉伸会改变文字形态，反而看不清考生屏幕上是什么；
 * 留边的黑边对 JPEG 几乎不占体积。16:9 屏幕正好铺满，不留边。
 */
export function fitRect(
  sourceWidth: number,
  sourceHeight: number,
  targetWidth = SNAPSHOT_WIDTH,
  targetHeight = SNAPSHOT_HEIGHT,
): { x: number; y: number; width: number; height: number } {
  const safeWidth = sourceWidth > 0 ? sourceWidth : targetWidth
  const safeHeight = sourceHeight > 0 ? sourceHeight : targetHeight
  const scale = Math.min(targetWidth / safeWidth, targetHeight / safeHeight)
  const width = Math.max(1, Math.round(safeWidth * scale))
  const height = Math.max(1, Math.round(safeHeight * scale))
  return {
    x: Math.round((targetWidth - width) / 2),
    y: Math.round((targetHeight - height) / 2),
    width,
    height,
  }
}

function describeError(error: unknown): string {
  if (error instanceof ApiError) return error.message
  return error instanceof Error ? error.message : '监控上报失败'
}

/**
 * 请求屏幕共享，返回视频流；用户拒绝或浏览器不支持时返回 `null`。
 *
 * **必须在用户手势里调用**（点击处理函数的最外层）—— 一旦中间 `await` 过别的东西，
 * 浏览器就不再认这个手势，`getDisplayMedia` 会直接抛 `NotAllowedError`。
 * 所以考试页把它放在「开始答题」点击处理的**开头**，而不是等 `startExam` 返回之后。
 */
export async function requestDisplayMedia(): Promise<MediaStream | null> {
  if (typeof navigator === 'undefined' || !navigator.mediaDevices?.getDisplayMedia) {
    return null
  }
  try {
    return await navigator.mediaDevices.getDisplayMedia({
      video: { frameRate: 1 },
      audio: false,
    })
  } catch {
    return null
  }
}

export function useProctor(options: UseProctorOptions): UseProctorReturn {
  const running = ref(false)
  const screenShare = ref<ScreenShareState | null>(null)
  const snapshotsUsed = ref(0)
  const tabHiddenCount = ref(0)
  const windowBlurCount = ref(0)
  const clientInfoSent = ref(false)
  const lastError = ref<string | null>(null)

  let queue: ProctorEventPayload[] = []
  let stream: MediaStream | null = null
  let video: HTMLVideoElement | null = null
  let heartbeatTimer: number | undefined
  let snapshotTimer: number | undefined
  let tabCaptureTimer: number | undefined
  let stopped = false

  /**
   * `sendBeacon` 不走 axios，因此必须自己拼上 API 基址——
   * 硬编码 `/api/...` 在设置了 `VITE_API_BASE`（前后端不同源）时会打到前端域名上。
   */
  const eventsUrl = (): string =>
    `${import.meta.env.VITE_API_BASE ?? '/api'}/exam/take/${encodeURIComponent(options.token)}/events`

  function clearTimer(timer: number | undefined): undefined {
    if (timer !== undefined) window.clearTimeout(timer)
    return undefined
  }

  function clearInterval(timer: number | undefined): undefined {
    if (timer !== undefined) window.clearInterval(timer)
    return undefined
  }

  function enqueue(event: ProctorEventPayload): void {
    queue.push(event)
    if (queue.length > MAX_QUEUE_SIZE) {
      queue.splice(0, queue.length - MAX_QUEUE_SIZE)
    }
  }

  function record(eventType: ProctorEventPayload['event_type'], payload?: Record<string, unknown>): void {
    enqueue({
      event_type: eventType,
      payload: payload ?? null,
      occurred_at: new Date().toISOString(),
    })
  }

  /** 投递队列。`beacon` 用于页面正在被切走 / 卸载的时刻。 */
  async function flush(beacon = false): Promise<void> {
    if (!queue.length) return
    const submissionToken = options.submissionToken()
    if (!submissionToken) return
    const pending = queue
    queue = []

    if (beacon && typeof navigator !== 'undefined' && typeof navigator.sendBeacon === 'function') {
      let idx = 0
      while (idx < pending.length) {
        const chunk = pending.slice(idx, idx + MAX_EVENTS_BATCH)
        const body = JSON.stringify({
          submission_token: submissionToken,
          events: chunk,
        })
        if (!navigator.sendBeacon(eventsUrl(), new Blob([body], { type: 'application/json' }))) {
          break
        }
        idx += MAX_EVENTS_BATCH
      }
      if (idx >= pending.length) return
      // 未被 sendBeacon 接走的剩余批次继续走下面的 fetch 上报
      pending.splice(0, idx)
    }

    for (let idx = 0; idx < pending.length; idx += MAX_EVENTS_BATCH) {
      const chunk = pending.slice(idx, idx + MAX_EVENTS_BATCH)
      try {
        const sentAt = Date.now()
        const response = await reportProctorEvents(options.token, submissionToken, chunk)
        // 服务端时间回带：减去往返的一半作为粗略补偿，用于校准倒计时
        if (response.server_at && options.onServerTime) {
          const serverNow = new Date(response.server_at).getTime()
          if (!Number.isNaN(serverNow)) {
            options.onServerTime(new Date(serverNow - (Date.now() - sentAt) / 2).toISOString())
          }
        }
      } catch (error) {
        // 网络异常时把当前及未发批次放回队列，等下次心跳重试；业务拒绝（如已交卷）直接丢弃
        if (error instanceof ApiError && error.code === NETWORK_ERROR_CODE) {
          queue = [...pending.slice(idx), ...queue].slice(-MAX_QUEUE_SIZE)
        }
        lastError.value = describeError(error)
        return
      }
    }
  }

  function recordAnomaly(eventType: ProctorEventPayload['event_type']): void {
    record(eventType)
    // 异常必须立刻送出去：切屏那一刻页面可能马上被挂起
    void flush(true)
  }

  /**
   * 上报一个防作弊约束事件（供 `useExamGuard` 这类外部约束模块调用）。
   *
   * 与内部异常同样**立即投递**：退出全屏、粘贴被拦这些时刻，页面紧接着就可能
   * 失焦或被切走，攒到下次心跳多半已经晚了。
   */
  function reportViolation(
    eventType: ProctorEventType,
    payload?: Record<string, unknown>,
  ): void {
    record(eventType, payload)
    void flush(true)
  }

  // ---------------- 心跳 ----------------

  async function heartbeat(): Promise<void> {
    record(PROCTOR_EVENT.HEARTBEAT, {
      question_no: options.currentQuestionNo(),
      snapshots: snapshotsUsed.value,
      screen_share: screenShare.value,
    })
    await flush(false)
  }

  // ---------------- 切屏 ----------------

  function onVisibilityChange(): void {
    if (document.visibilityState !== 'hidden') return
    tabHiddenCount.value += 1
    recordAnomaly(PROCTOR_EVENT.TAB_HIDDEN)
    scheduleTabHiddenCapture()
  }

  /**
   * 是否正在等待系统的屏幕共享选择器。
   *
   * 选择器是**浏览器原生窗口**，弹出时页面必然失焦——原来这会被记成一次
   * 「切出考试页面」，考生点「重新授权」等于给自己记一笔违规。
   */
  let awaitingPicker = false

  function onWindowBlur(): void {
    if (awaitingPicker) return
    windowBlurCount.value += 1
    recordAnomaly(PROCTOR_EVENT.WINDOW_BLUR)
  }

  function onWindowFocus(): void {
    // 回到页面时把积压事件补送，网络此刻通常已恢复
    void flush(false)
  }

  // ---------------- 环境信息 ----------------

  async function sendClientInfo(): Promise<void> {
    const submissionToken = options.submissionToken()
    if (!submissionToken) return
    try {
      await reportClientInfo(options.token, collectClientInfo(submissionToken))
      clientInfoSent.value = true
    } catch (error) {
      lastError.value = describeError(error)
    }
  }

  // ---------------- 屏幕抓拍 ----------------

  function detachVideo(): void {
    if (video) {
      video.srcObject = null
      video.remove()
      video = null
    }
  }

  function stopStream(): void {
    stream?.getTracks().forEach((track) => track.stop())
    stream = null
    detachVideo()
  }

  async function attachVideo(): Promise<void> {
    if (!stream) return
    detachVideo()
    const element = document.createElement('video')
    element.srcObject = stream
    element.muted = true
    element.playsInline = true
    // 放到视口外而不是 display:none——后者会让部分浏览器停止解码
    element.style.cssText =
      'position:fixed;left:-10000px;top:0;width:1px;height:1px;opacity:0;pointer-events:none;'
    document.body.appendChild(element)
    try {
      await element.play()
    } catch {
      // 自动播放被拦截时仍可尝试截帧（部分浏览器允许已授权流的播放）
    }
    video = element
  }

  function grabFrame(): Promise<Blob | null> {
    return new Promise((resolve) => {
      if (!video || video.readyState < 2) {
        resolve(null)
        return
      }
      const canvas = document.createElement('canvas')
      canvas.width = SNAPSHOT_WIDTH
      canvas.height = SNAPSHOT_HEIGHT
      const context = canvas.getContext('2d')
      if (!context) {
        resolve(null)
        return
      }
      context.fillStyle = '#000'
      context.fillRect(0, 0, SNAPSHOT_WIDTH, SNAPSHOT_HEIGHT)
      const rect = fitRect(video.videoWidth, video.videoHeight)
      context.drawImage(video, rect.x, rect.y, rect.width, rect.height)
      canvas.toBlob(
        (blob) => resolve(blob),
        'image/jpeg',
        SNAPSHOT_JPEG_QUALITY,
      )
    })
  }

  async function capture(reason: SnapshotReason): Promise<void> {
    if (stopped || !stream || !video) return
    if (snapshotsUsed.value >= SNAPSHOT_LIMIT) return

    const submissionToken = options.submissionToken()
    if (!submissionToken) return

    const blob = await grabFrame()
    if (!blob) return

    try {
      const result = await uploadProctorSnapshot(
        options.token,
        submissionToken,
        blob,
        reason,
      )
      snapshotsUsed.value = result.used
    } catch (error) {
      lastError.value = describeError(error)
    }
  }

  function clearSnapshotTimer(): void {
    snapshotTimer = clearTimer(snapshotTimer)
  }

  function scheduleSnapshot(delay: number, reason: SnapshotReason): void {
    clearSnapshotTimer()
    snapshotTimer = window.setTimeout(() => {
      void capture(reason).finally(() => {
        if (!stopped) scheduleSnapshot(nextSnapshotDelay(), 'interval')
      })
    }, delay)
  }

  function scheduleTabHiddenCapture(): void {
    tabCaptureTimer = clearTimer(tabCaptureTimer)
    tabCaptureTimer = window.setTimeout(() => {
      void capture('tab_hidden')
    }, TAB_HIDDEN_CAPTURE_DELAY_MS)
  }

  /** 采用一个已经拿到的流（调用方在用户手势里请求的，或下面自己请求的）。 */
  async function adoptStream(next: MediaStream): Promise<void> {
    stream = next
    screenShare.value = 'granted'
    const track = next.getVideoTracks()[0]
    track?.addEventListener('ended', () => {
      // 考生点了「停止共享」
      screenShare.value = 'stopped'
      clearSnapshotTimer()
      record(PROCTOR_EVENT.SCREEN_SHARE_STOPPED)
      void flush(true)
    })

    await attachVideo()
    scheduleSnapshot(FIRST_SNAPSHOT_DELAY_MS, 'first')
  }

  async function requestScreenShare(): Promise<void> {
    if (stopped) return

    if (
      typeof navigator === 'undefined' ||
      !navigator.mediaDevices ||
      typeof navigator.mediaDevices.getDisplayMedia !== 'function'
    ) {
      screenShare.value = 'unsupported'
      record(PROCTOR_EVENT.SCREEN_SHARE_UNSUPPORTED)
      await flush(false)
      return
    }

    awaitingPicker = true
    let granted: MediaStream | null = null
    try {
      granted = await requestDisplayMedia()
    } finally {
      // 选择器关掉后焦点会回来，这里立刻解除屏蔽，避免真的切屏被漏记
      awaitingPicker = false
    }
    if (!granted) {
      // 用户拒绝授权：降级为仅切屏检测，不阻断答题（规划书 11.5）
      screenShare.value = 'denied'
      record(PROCTOR_EVENT.SCREEN_SHARE_DENIED)
      await flush(false)
      return
    }

    await adoptStream(granted)
  }

  // ---------------- 生命周期 ----------------

  /**
   * 启动监考。
   *
   * `preGrantedStream` 是调用方**在用户手势里**已经拿到的屏幕流（见
   * `requestDisplayMedia` 的说明）。传了就直接采用；若 `alreadyPrompted` 为 true
   * 但流为空，说明用户刚刚已经拒绝或环境不支持，不再二次弹窗，仅记录事件。
   */
  async function start(
    preGrantedStream?: MediaStream | null,
    options?: { alreadyPrompted?: boolean },
  ): Promise<void> {
    if (running.value) return
    running.value = true
    stopped = false

    document.addEventListener('visibilitychange', onVisibilityChange)
    window.addEventListener('blur', onWindowBlur)
    window.addEventListener('focus', onWindowFocus)
    heartbeatTimer = window.setInterval(() => {
      void heartbeat()
    }, HEARTBEAT_INTERVAL_MS)

    await sendClientInfo()
    void heartbeat()

    if (preGrantedStream) {
      await adoptStream(preGrantedStream)
    } else if (options?.alreadyPrompted) {
      const supported =
        typeof navigator !== 'undefined' &&
        Boolean(navigator.mediaDevices) &&
        typeof navigator.mediaDevices.getDisplayMedia === 'function'
      screenShare.value = supported ? 'denied' : 'unsupported'
      record(
        supported
          ? PROCTOR_EVENT.SCREEN_SHARE_DENIED
          : PROCTOR_EVENT.SCREEN_SHARE_UNSUPPORTED,
      )
      await flush(false)
    } else if (screenShare.value !== 'denied' && screenShare.value !== 'unsupported') {
      await requestScreenShare()
    }
  }

  async function stop(): Promise<void> {
    if (!running.value) return
    running.value = false
    stopped = true

    document.removeEventListener('visibilitychange', onVisibilityChange)
    window.removeEventListener('blur', onWindowBlur)
    window.removeEventListener('focus', onWindowFocus)

    heartbeatTimer = clearInterval(heartbeatTimer)
    clearSnapshotTimer()
    tabCaptureTimer = clearTimer(tabCaptureTimer)

    stopStream()
    // 交卷前把最后一批事件送出去（调用方应先 await stop 再 submit）
    await flush(false)
  }

  onUnmounted(stop)

  return {
    running,
    screenShare,
    snapshotsUsed,
    tabHiddenCount,
    windowBlurCount,
    clientInfoSent,
    lastError,
    start,
    stop,
    /** 只把待发事件送出去，**不停心跳与抓拍**。
     *  交卷前用它：提交失败时监考还得继续工作，停掉就要重新授权共享屏幕了。 */
    flushPending: () => flush(false),
    requestScreenShare,
    reportViolation,
  }
}
