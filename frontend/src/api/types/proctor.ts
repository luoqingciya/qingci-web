/** 监考事件类型，与后端 `ProctorEventType` 一一对应。 */
export const PROCTOR_EVENT = {
  TAB_HIDDEN: 'tab_hidden',
  WINDOW_BLUR: 'window_blur',
  HEARTBEAT: 'heartbeat',
  SNAPSHOT: 'snapshot',
  SCREEN_SHARE_DENIED: 'screen_share_denied',
  SCREEN_SHARE_STOPPED: 'screen_share_stopped',
  SCREEN_SHARE_UNSUPPORTED: 'screen_share_unsupported',
  CLIENT_INFO: 'client_info',
  // 防作弊约束类（规划书 11.10）：拦截到就上报，是否处置由监考人判断
  FULLSCREEN_EXIT: 'fullscreen_exit',
  PASTE_BLOCKED: 'paste_blocked',
  DUPLICATE_TAB: 'duplicate_tab',
} as const

export type ProctorEventType = (typeof PROCTOR_EVENT)[keyof typeof PROCTOR_EVENT]

/** 屏幕共享当前状态。 */
export type ScreenShareState = 'granted' | 'denied' | 'stopped' | 'unsupported'

export const SCREEN_SHARE_LABELS: Record<ScreenShareState, string> = {
  granted: '共享中',
  denied: '已拒绝',
  stopped: '已停止',
  unsupported: '不支持',
}

export interface ClientInfoPayload {
  submission_token: string
  os_name?: string | null
  os_version?: string | null
  browser_name?: string | null
  browser_version?: string | null
  device_type?: string | null
  screen?: string | null
  pixel_ratio?: number | null
  language?: string | null
  timezone?: string | null
  fingerprint?: string | null
  user_agent?: string | null
}

export interface ProctorEventPayload {
  event_type: ProctorEventType
  payload?: Record<string, unknown> | null
  occurred_at?: string | null
}

export interface MonitorClientInfo {
  ip: string | null
  ip_region: string | null
  user_agent: string | null
  os_name: string | null
  os_version: string | null
  browser_name: string | null
  browser_version: string | null
  device_type: string | null
  screen: string | null
  pixel_ratio: number | null
  language: string | null
  timezone: string | null
  fingerprint: string | null
  collected_at: string | null
}

export interface MonitorSnapshotRef {
  id: number
  url: string
  captured_at: string | null
}

export interface MonitorRow {
  submission_id: number
  participant_id: number
  name: string
  student_no: string
  status: number
  status_label: string
  started_at: string | null
  submitted_at: string | null
  total_score: number
  question_count: number
  answered_count: number
  current_question_no: number | null
  online: boolean
  last_heartbeat_at: string | null
  last_event_at: string | null
  tab_hidden_count: number
  window_blur_count: number
  anomaly_count: number
  snapshot_count: number
  latest_snapshot: MonitorSnapshotRef | null
  screen_share_state: ScreenShareState | null
  client: MonitorClientInfo | null
}

export interface MonitorSummary {
  participant_count: number
  submission_count: number
  in_progress_count: number
  submitted_count: number
  online_count: number
  offline_count: number
  anomaly_total: number
  snapshot_total: number
}

export interface MonitorOverview {
  exam: {
    id: number
    title: string
    mode: number
    status: number
    duration_min: number | null
    start_at: string | null
    end_at: string | null
  }
  summary: MonitorSummary
  rows: MonitorRow[]
  server_at: string | null
}

export interface SubmissionSnapshot {
  id: number
  url: string
  size: number | null
  ip: string | null
  captured_at: string | null
}
