/** 兼容现有页面。API 实现与新类型从对应业务模块直接导入，避免循环依赖。 */
export type { Paged, UploadResult, ListQuery } from './types/common'

export type {
  SocialLink,
  HomeWidget,
  SiteTheme,
  SiteConfig,
  AboutContent,
  SiteConfigUpdate,
} from './types/home'

export { POST_STATUS } from './types/blog'
export type {
  Category,
  Tag,
  TaxonomyRow,
  PostBrief,
  PostNeighbor,
  PostDetail,
  ArchiveYear,
  ArchivePost,
  ArchiveGroup,
  PostWritePayload,
} from './types/blog'

export type { ShareListQuery, Share, ShareWritePayload } from './types/share'

export type {
  SessionUser,
  LoginSession,
  SetupStatus,
  PasskeyCredential,
  TotpSetupResult,
  RegistrationOptionsJSON,
  AuthenticationOptionsJSON,
  PublicKeyCredentialDescriptorJSON,
  RegistrationResponseJSON,
  AuthenticationResponseJSON,
  LoginFinishResult,
} from './types/auth'

export { TODO_STATUS } from './types/workspace'
export type {
  Todo,
  TodoWritePayload,
  Note,
  NoteWritePayload,
  DashboardTodoStats,
  Dashboard,
  TodoListQuery,
  AIStatus,
  AIParsedTodo,
} from './types/workspace'

export { EXAM_MODE, EXAM_STATUS, QUESTION_TYPE_LABELS } from './types/exam'
export type {
  Exam,
  ExamWritePayload,
  PurgePreview,
  QuestionOption,
  ExamQuestion,
  QuestionWritePayload,
  TakeInfo,
  JudgeResult,
  ExamListQuery,
  WrongBookState,
  WrongBookItem,
  WrongBookCounts,
  WrongBookData,
  WrongSolution,
  WrongReviewResult,
} from './types/exam'

export { SUBMISSION_STATUS } from './types/submissions'
export type {
  Participant,
  StartExamResult,
  SubmissionSummary,
  SubmissionRow,
  SubmissionAnswer,
  SubmissionDetail,
  ExamResultAnswer,
  ExamResult,
} from './types/submissions'

export { PROCTOR_EVENT, SCREEN_SHARE_LABELS } from './types/proctor'
export type {
  ProctorEventType,
  ScreenShareState,
  ClientInfoPayload,
  ProctorEventPayload,
  MonitorClientInfo,
  MonitorSnapshotRef,
  MonitorRow,
  MonitorSummary,
  MonitorOverview,
  SubmissionSnapshot,
} from './types/proctor'

export type {
  ScoreBand,
  ExamStatsSummary,
  ExamQuestionStat,
  KnowledgeStat,
  SharedIdentityGroups,
  ExamStatistics,
  StudentReportAnswer,
  StudentReportProctor,
  StudentReport,
} from './types/reports'

export type {
  SearchKind,
  SearchGroupType,
  SearchHit,
  SearchGroup,
  SearchResult,
} from './types/search'
