/** 与后端统一响应格式对应的类型定义。 */

export interface SocialLink {
  name: string
  url: string
}

export type HomeWidget = 'clock' | 'quote' | 'random'

/** 外观设置（规划书未定义，属视觉改版新增）。 */
export interface SiteTheme {
  /** 背景图；留空则用内置的夜空渐变 */
  background_image: string | null
  /** 背景图模糊半径（px） */
  background_blur: number
  /** 遮罩浓度（%），越高前景文字越清楚 */
  background_dim: number
  /** 背景是否固定（滚动时不动） */
  background_fixed: boolean
  /** 旧配置无此键时显示全部，空数组表示全部关闭。 */
  home_widgets?: HomeWidget[]
  /** 主色 #RRGGBB；留空用默认樱粉 */
  accent: string | null
  /** 副色 #RRGGBB，用于渐变 */
  accent_secondary: string | null
}

export interface SiteConfig {
  site_name: string
  tagline: string | null
  /** 站点图标（favicon）：站内路径或完整 URL；留空用内置默认 */
  favicon: string | null
  hero_images: string[]
  footer_text: string | null
  social_links: SocialLink[]
  theme: SiteTheme
  icp_enabled: boolean
  icp_number: string | null
  icp_link: string | null
  police_enabled: boolean
  police_number: string | null
  police_link: string | null
  police_icon: string | null
  updated_at: string | null
}

/** 关于页内容（对应 GET /api/v1/home/about 的 data）。 */
export interface AboutContent {
  about_content: string
  updated_at: string | null
}

/** 站点配置的可更新字段。 */
export type SiteConfigUpdate = Partial<Omit<SiteConfig, 'updated_at'>>

// ---------------- 博客 ----------------

/** 文章状态，与后端规划书 5.3 的数值语义一致。 */
export const POST_STATUS = {
  DRAFT: 0,
  PUBLISHED: 1,
} as const

export interface Category {
  id: number
  name: string
  slug: string
}

export interface Tag {
  id: number
  name: string
  slug: string
}

/**
 * 后台分类 / 标签列表行。
 *
 * 比公开列表多一个 `post_count`——管理页要显示「被几篇文章使用」，
 * 删除前用户得知道这一删会牵动多少内容。
 */
export interface TaxonomyRow {
  id: number
  name: string
  slug: string
  post_count: number
}

export interface PostBrief {
  id: number
  title: string
  slug: string
  summary: string | null
  cover: string | null
  category: Category | null
  tags: Tag[]
  status: number
  published_at: string | null
  created_at: string | null
  updated_at: string | null
}

/** 相邻文章的跳转信息（上一篇 / 下一篇）。 */
export interface PostNeighbor {
  slug: string
  title: string
}

export interface PostDetail extends PostBrief {
  content: string
  /** 阅读数：含本次访问（公开详情原子自增；草稿与后台预览不计数） */
  views: number
  /** 列表里上面那篇（更新）；已是最新时为 null */
  prev: PostNeighbor | null
  /** 列表里下面那篇（更旧）；已是最旧时为 null */
  next: PostNeighbor | null
  /** 相关文章（按共同标签推荐），最多 3 条 */
  related: PostNeighbor[]
}

export interface ArchiveYear {
  year: number
  total: number
}

/** 归档分组里的一篇文章。只带归档页用得到的字段（不含摘要/封面/分类标签）。 */
export interface ArchivePost {
  slug: string
  title: string
  published_at: string
}

/** 归档页用：某一年及其全部文章（`/archive/all` 一次返回所有年份）。 */
export interface ArchiveGroup extends ArchiveYear {
  posts: ArchivePost[]
}

/** 后端统一的分页响应体。 */
export interface Paged<T> {
  items: T[]
  total: number
  page: number
  page_size: number
}

/** 文章写入负载（创建与部分更新共用）。 */
export interface PostWritePayload {
  title?: string
  slug?: string | null
  summary?: string | null
  content?: string
  cover?: string | null
  category_id?: number | null
  tag_ids?: number[]
}

export interface UploadResult {
  url: string
  thumb_url: string | null
  size: number
  mime: string
}

export interface ListQuery {
  page?: number
  page_size?: number
  keyword?: string
  sort_by?: string
  order?: 'asc' | 'desc'
  category?: string
  tag?: string
  status?: number
}

export interface ShareListQuery extends ListQuery {
  mood?: string
}

// ---------------- 认证 ----------------

export interface SessionUser {
  id: number
  username: string
  display_name: string
  created_at?: string | null
  passkey_count?: number
  totp_enabled?: boolean
  recovery_codes_remaining?: number
  /** 是否已设置密码。历史账号可能为 false，此时密码登录入口不可用。 */
  password_set?: boolean
  password_changed_at?: string | null
}

/** 一条登录会话（安全设置里「已登录设备」列表用）。 */
export interface LoginSession {
  id: number
  /** 原始 UA 串；展示时解析成「Chrome · Windows」这类可读文案 */
  user_agent: string | null
  current_ip_address?: string | null
  ip_address: string | null
  created_at: string | null
  last_seen_at: string | null
  expires_at: string | null
  /** 是否就是当前这台设备（当前设备不提供撤销） */
  current: boolean
}

export interface SetupStatus {
  initialized: boolean
  /** 账号已建但还没有任何 Passkey：初始化向导停在第二步 */
  has_passkey: boolean
  /** 服务端配置了 SETUP_TOKEN 时为 true，初始化表单要显示口令输入框 */
  requires_token: boolean
}

export interface PasskeyCredential {
  credential_id: string
  name: string
  transports: string[]
  created_at: string | null
  last_used_at: string | null
  backup_eligible: boolean
}

export interface TotpSetupResult {
  secret: string
  otpauth_uri: string
  issuer: string
}

/**
 * WebAuthn 选项与响应。
 *
 * 形状由后端 py_webauthn 的 `options_to_json` 决定：二进制字段一律 base64url 编码，
 * 前端负责在调用浏览器 API 时转成 ArrayBuffer，回传时再转回 base64url。
 */
export interface RegistrationOptionsJSON {
  rp: { id: string; name: string }
  user: { id: string; name: string; displayName: string }
  challenge: string
  pubKeyCredParams: Array<{ type: string; alg: number }>
  timeout?: number
  attestation?: string
  authenticatorSelection?: Record<string, unknown>
  excludeCredentials?: PublicKeyCredentialDescriptorJSON[]
}

export interface AuthenticationOptionsJSON {
  challenge: string
  rpId?: string
  timeout?: number
  allowCredentials?: PublicKeyCredentialDescriptorJSON[]
  userVerification?: string
}

export interface PublicKeyCredentialDescriptorJSON {
  id: string
  type?: string
  transports?: string[]
}

export interface RegistrationResponseJSON {
  id: string
  rawId: string
  type: string
  response: {
    clientDataJSON: string
    attestationObject: string
    transports?: string[]
  }
  clientExtensionResults?: Record<string, unknown>
}

export interface AuthenticationResponseJSON {
  id: string
  rawId: string
  type: string
  response: {
    clientDataJSON: string
    authenticatorData: string
    signature: string
    userHandle?: string | null
  }
  clientExtensionResults?: Record<string, unknown>
}

/** 登录完成的结果：要么已签发会话，要么还需第二因子。 */
export type LoginFinishResult =
  | { status: 'authenticated'; username: string; display_name: string }
  | { status: 'totp_required'; pending_token: string; methods: string[] }

// ---------------- 生活分享 ----------------

export interface Share {
  id: number
  content: string
  images: string[]
  mood: string | null
  created_at: string | null
}

export interface ShareWritePayload {
  content?: string
  images?: string[]
  mood?: string | null
}

// ---------------- 工作台 ----------------

/** 待办状态，与规划书 5.5 的数值语义一致。 */
export const TODO_STATUS = {
  PENDING: 0,
  DONE: 1,
  ARCHIVED: 2,
} as const

export interface Todo {
  id: number
  title: string
  description: string | null
  due_at: string | null
  priority: number
  status: number
  overdue: boolean
  created_at: string | null
  updated_at: string | null
}

export interface TodoWritePayload {
  title?: string
  description?: string | null
  due_at?: string | null
  priority?: number
}

export interface Note {
  id: number
  content: string
  tags: string[]
  created_at: string | null
  updated_at: string | null
}

export interface NoteWritePayload {
  content?: string
  tags?: string[] | null
}

export interface DashboardTodoStats {
  pending: number
  due_today: number
  overdue: number
}

export interface Dashboard {
  recent_posts: PostBrief[]
  recent_shares: Share[]
  todos: DashboardTodoStats
  notes_count: number
  drafts_count: number
  /** 待评判答卷数（规划书 10.4 的红点）。实时统计，不是缓存值。 */
  pending_reviews: number
  review_groups: { exam_id: number; title: string; count: number }[]
  due_tasks: Todo[]
  /** 本次团聚数据的服务端时刻。每次请求都重新计算，故它就是「统计截至时间」。 */
  generated_at: string | null
}

export interface TodoListQuery extends ListQuery {
  due?: 'today' | 'overdue'
  tz_offset_minutes?: number
}

export interface AIStatus {
  enabled: boolean
}

export interface AIParsedTodo {
  title: string
  description: string | null
  due_at: string | null
  priority: number
}

// ---------------- 考试 ----------------

/** 考试模式，与规划书 5.6 的数值语义一致。 */
export const EXAM_MODE = {
  PRACTICE: 1,
  EXAM: 2,
} as const

/** 考试状态：0 未发布 / 1 进行中 / 2 已结束。 */
export const EXAM_STATUS = {
  UNPUBLISHED: 0,
  RUNNING: 1,
  FINISHED: 2,
} as const

/** 题型：1 单选 2 多选 3 判断 4 填空 5 代码 6 简答。 */
export const QUESTION_TYPE_LABELS: Record<number, string> = {
  1: '单选',
  2: '多选',
  3: '判断',
  4: '填空',
  5: '代码',
  6: '简答',
}

export interface Exam {
  id: number
  title: string
  token: string
  mode: number
  duration_min: number | null
  start_at: string | null
  end_at: string | null
  status: number
  /** 及格线；为 null 时后端按满分 60% 计算（规划书 11.7） */
  pass_score: number | null
  archived: boolean
  archived_at: string | null
  deleted_at: string | null
  created_at: string | null
  question_count?: number
}

export interface ExamWritePayload {
  title?: string
  token?: string | null
  mode?: number
  duration_min?: number | null
  start_at?: string | null
  end_at?: string | null
  status?: number
  pass_score?: number | null
}

/** 彻底删除前的数据量预览（规划书 11.9）。 */
export interface PurgePreview {
  title: string
  participants: number
  submissions: number
  answers: number
  questions: number
  proctor_events: number
  proctor_snapshots: number
  snapshot_files: number
}

export interface QuestionOption {
  key: string
  text: string
}

export interface ExamQuestion {
  id: number
  order_no: number
  type: number
  type_label: string
  stem: string
  options: QuestionOption[]
  score: number
  knowledge_tags: string[]
  /** 仅后台视图包含 */
  answer?: string | null
  analysis?: string | null
}

export interface QuestionWritePayload {
  type: number
  stem: string
  options?: QuestionOption[]
  answer?: string | null
  analysis?: string | null
  knowledge_tags?: string[]
  score?: number
  order_no?: number
}

export interface TakeInfo {
  title: string
  token: string
  mode: number
  mode_label: string
  status: number
  duration_min: number | null
  question_count: number
  total_score: number
  /** 考试已结束：仍允许查分，但不再显示开考表单 */
  ended: boolean
}

export interface JudgeResult {
  question_id: number
  type: number
  auto_scored: boolean
  correct: boolean | null
  score: number
  needs_manual_review: boolean
  answer: string | null
  analysis: string | null
  /** 判题带 learner_key 时返回：错题本登记 / 阶段推进结果 */
  wrongbook?: WrongBookState | null
}

// ---------------- 错题本（刷题模式，learner_key 归属） ----------------

/** 判题 / 复习后的错题本状态块。 */
export interface WrongBookState {
  recorded: boolean
  stage: number | null
  wrong_count: number
  next_review_at: string | null
  mastered: boolean
}

/** 错题本条目：题目数据来自服务端（考试删除时条目随之 CASCADE）。 */
export interface WrongBookItem {
  question_id: number
  exam_id: number
  exam_title: string
  type: number
  type_label: string
  stem: string
  options: QuestionOption[]
  score: number
  wrong_count: number
  stage: number
  next_review_at: string | null
  last_wrong_at: string
}

export interface WrongBookCounts {
  due: number
  upcoming: number
  mastered: number
}

export interface WrongBookData {
  counts: WrongBookCounts
  due: WrongBookItem[]
  upcoming: WrongBookItem[]
  mastered: WrongBookItem[]
}

/** 错题解析：只读，不推进复习阶段（用于「先看解析再自评」）。 */
export interface WrongSolution {
  question_id: number
  type: number
  answer: string | null
  analysis: string | null
}

/** 复习作答结果：判卷信息 + 错题本状态推进。 */
export interface WrongReviewResult extends WrongBookState {
  question_id: number
  correct: boolean
  needs_manual_review: boolean
  answer: string | null
  analysis: string | null
}

export interface ExamListQuery extends ListQuery {
  group?: 'default' | 'archived' | 'trash'
}

// ---------------- 考试模式 ----------------

/** 答卷状态：0 进行中 / 1 待评判 / 2 已完成。 */
export const SUBMISSION_STATUS = {
  IN_PROGRESS: 0,
  PENDING_REVIEW: 1,
  COMPLETED: 2,
} as const

export interface Participant {
  id: number
  name: string
  student_no: string
  has_submission: boolean
  submission_status: number | null
}

export interface StartExamResult {
  submission_token: string
  submission_id: number
  started_at: string | null
  deadline: string | null
  /** 服务端当前时间：前端用它算时钟偏移，避免考生设备时钟不准导致误判超时 */
  server_now: string | null
  duration_min: number | null
  name: string
  student_no: string
  questions: ExamQuestion[]
  saved_answers: Record<string, string>
  saved_revisions: Record<string, number>
  /** 断线重连回填：每题已累计的答题秒数（覆盖写，必须先回填再累加） */
  saved_times: Record<string, number>
}

export interface SubmissionSummary {
  submission_id: number
  status: number
  status_label: string
  total_score: number
  started_at: string | null
  submitted_at: string | null
}

export interface SubmissionRow extends SubmissionSummary {
  participant_id: number
  name: string
  student_no: string
  max_score: number
  pending_review_count: number
}

export interface SubmissionAnswer {
  id: number
  question_id: number
  order_no: number
  type: number
  type_label: string
  stem: string
  max_question_score: number
  user_answer: string | null
  score: number
  auto_scored: boolean
  needs_manual_review: boolean
  reviewer_comment: string | null
  time_spent_sec: number | null
  /** 仅后台答卷详情包含 */
  reference_answer?: string | null
}

export interface SubmissionDetail extends SubmissionSummary {
  exam_id: number
  name: string
  student_no: string
  answers: SubmissionAnswer[]
}

export interface ExamResultAnswer {
  question_id: number
  order_no: number
  type: number
  type_label: string
  stem: string
  max_question_score: number
  score: number
  answered: boolean
  needs_manual_review: boolean
  reviewer_comment: string | null
}

export interface ExamResult extends SubmissionSummary {
  title: string
  name: string
  student_no: string
  max_score: number
  answers: ExamResultAnswer[]
}

// ---------------- 防作弊监控（规划书 11.5 / 11.6） ----------------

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

// ---------------- 统计分析（规划书 11.7） ----------------

export interface ScoreBand {
  label: string
  low: number
  high: number
  count: number
}

export interface ExamStatsSummary {
  participant_count: number
  submitted_count: number
  /** 待评判答卷数；> 0 时统计为暂定值 */
  pending_review_count: number
  participation_rate: number | null
  max_score: number
  pass_score: number
  pass_rate: number | null
  passed_count: number
  avg_score: number | null
  median_score: number | null
  std_score: number | null
  highest_score: number | null
  lowest_score: number | null
  score_distribution: ScoreBand[]
}

export interface ExamQuestionStat {
  question_id: number
  order_no: number
  type: number
  score: number
  knowledge_tags: string[]
  answered_count: number
  correct_count: number
  correct_rate: number | null
  avg_score: number | null
  avg_score_rate: number | null
  /** 区分度 = 高分组得分率 − 低分组得分率（各取 27%） */
  discrimination: number | null
}

export interface KnowledgeStat {
  tag: string
  question_count: number
  answered_count: number
  max_score: number
  earned: number
  mastery: number | null
}

export interface SharedIdentityGroups {
  ip_groups: { ip: string; student_nos: string[]; count: number }[]
  fingerprint_groups: { fingerprint: string; student_nos: string[]; count: number }[]
  /** 同一 IP **且**同一指纹下出现多个学号：同一台设备换学号登录 */
  strong_groups: { ip: string; fingerprint: string; student_nos: string[]; count: number }[]
  flagged_student_nos: string[]
}

export interface ExamStatistics {
  exam: {
    id: number
    title: string
    mode: number
    status: number
    pass_score: number | null
  }
  summary: ExamStatsSummary
  questions: ExamQuestionStat[]
  knowledge: KnowledgeStat[]
  shared_identities: SharedIdentityGroups
}

export interface StudentReportAnswer {
  question_id: number
  order_no: number
  type: number
  type_label: string
  stem: string
  score: number
  knowledge_tags: string[]
  answered: boolean
  earned: number
  time_spent_sec: number | null
  user_answer: string | null
  reference_answer: string | null
  needs_manual_review: boolean
  reviewer_comment: string | null
}

export interface StudentReportProctor {
  tab_hidden_count: number
  window_blur_count: number
  anomaly_count: number
  snapshot_count: number
  latest_snapshot: MonitorSnapshotRef | null
}

export interface StudentReport {
  exam: { id: number; title: string; mode: number; participant_count: number }
  submission_id: number
  participant_id: number
  student_no: string
  name: string
  status: number
  total_score: number
  max_score: number
  rank: number
  total_students: number
  percentile: number | null
  submitted_at: string | null
  time_spent_sec: number
  answers: StudentReportAnswer[]
  knowledge: { tag: string; max_score: number; earned: number; mastery: number | null }[]
  proctor: StudentReportProctor
}

// ---------------- 聚合搜索（规划书第十二章） ----------------

export type SearchKind = 'all' | 'post' | 'question' | 'share'

/** 检索结果类型（与后端 `groups[].type` 对应）。 */
export type SearchGroupType = 'post' | 'question' | 'share'

export interface SearchHit {
  id: string
  title: string
  /** 高亮片段，含 `<em>` 标记；渲染前必须净化 */
  snippet: string
  slug: string | null
  tags: string[]
  category_name: string
  published_at: string | null
  exam_id: number | null
  exam_title: string | null
  order_no: number | null
  type: number | null
  type_label: string | null
  stem: string | null
  score: number | null
  created_at: string | null
  mood: string | null
}

export interface SearchGroup {
  type: SearchGroupType
  label: string
  total: number
  items: SearchHit[]
}

export interface SearchResult {
  query: string
  kind: SearchKind
  limit?: number
  offset?: number
  total: number
  groups: SearchGroup[]
  /** true = 全文引擎不可用，后端用标题/摘要/正文的 LIKE 兜底（结果不完整） */
  degraded: boolean
}
