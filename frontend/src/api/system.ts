/** 后台服务器状态与运行时观测 API。 */
import { http } from './client'

export interface HostInfo {
  hostname: string
  os_name: string
  os_version: string
  kernel_version: string
  arch: string
  uptime_seconds: number
  boot_time_epoch: number
  process_count: number
  in_container: boolean
}

export interface CpuInfo {
  brand: string
  physical_cores: number
  logical_cores: number
  frequency_mhz: number
  usage_percent: number
  per_core_percent: number[]
}

export interface LoadAvgInfo {
  one: number
  five: number
  fifteen: number
}

export interface MemoryInfo {
  total_bytes: number
  used_bytes: number
  available_bytes: number
  usage_percent: number
  swap_total_bytes: number
  swap_used_bytes: number
  swap_usage_percent: number
}

export interface DiskInfo {
  name: string
  mount_point: string
  fs_type: string
  total_bytes: number
  available_bytes: number
  used_bytes: number
  usage_percent: number
  is_removable: boolean
}

export interface NetworkInfo {
  name: string
  received_bytes: number
  transmitted_bytes: number
  rx_bytes_per_sec: number
  tx_bytes_per_sec: number
  rx_packets: number
  tx_packets: number
}

export interface NetworkTotalInfo {
  received_bytes: number
  transmitted_bytes: number
  rx_bytes_per_sec: number
  tx_bytes_per_sec: number
}

export interface ProcessInfo {
  pid: number
  name: string
  cpu_percent: number
  memory_bytes: number
}

export interface ContainerLimits {
  cgroup_version: string
  memory_limit_bytes: number | null
  memory_usage_bytes: number | null
  memory_usage_percent: number | null
  cpu_quota_cores: number | null
}

export interface DatabaseStatus {
  status: 'up' | 'down' | string
  latency_ms: number | null
  table_count?: number | null
  total_rows?: number | null
  data_bytes?: number | null
  index_bytes?: number | null
  free_bytes?: number | null
  maintenance_enabled?: boolean | null
  maintenance_interval_hours?: number | null
  maintenance_last_run?: Record<string, unknown> | null
  mysql_version?: string | null
  threads_connected?: number | null
  threads_running?: number | null
  max_connections?: number | null
  connection_usage_percent?: number | null
  buffer_pool_size_bytes?: number | null
  buffer_pool_hit_rate?: number | null
  slow_queries?: number | null
  slow_query_threshold_seconds?: number | null
  uptime_seconds?: number | null
  questions?: number | null
  detail?: string | null
}

export interface GatewayStatus {
  status: 'up' | 'offline' | string
  latency_ms: number | null
  url: string
}

export interface SslSummary {
  total: number
  active: number
  expiring_soon: number
  expired: number
  failed: number
  cert_dir: string
  reload_hook_configured: boolean
}

export interface AppRuntimeInfo {
  name: string
  version: string
  env: string
  runtime: string
  process_rss_bytes: number | null
  accel: {
    enabled: boolean
    backend: string
    version: string | null
  }
}

export interface ServerStatus {
  collected_at: string
  host: HostInfo
  cpu: CpuInfo
  load_avg: LoadAvgInfo
  memory: MemoryInfo
  container_limits?: ContainerLimits | null
  disks: DiskInfo[]
  networks: NetworkInfo[]
  network_total: NetworkTotalInfo
  top_processes: ProcessInfo[]
  app: AppRuntimeInfo
  database: DatabaseStatus
  gateway: GatewayStatus
  ssl: SslSummary
}

export interface ServerHistoryPoint {
  timestamp: string
  epoch: number
  cpu_percent: number
  memory_percent: number
  disk_percent: number | null
  database: { connections: number; usage_percent: number; slow_queries_delta: number | null } | null
  load_one: number
  rx_bytes_per_sec: number
  tx_bytes_per_sec: number
}

export interface ServerHistoryResult {
  interval_seconds: number
  count: number
  points: ServerHistoryPoint[]
}

export function fetchServerStatus(signal?: AbortSignal): Promise<ServerStatus> {
  return http.get<ServerStatus>('/system/status', { signal })
}

export function fetchServerHistory(limit = 360, signal?: AbortSignal): Promise<ServerHistoryResult> {
  return http.get<ServerHistoryResult>(`/system/history?limit=${limit}`, { signal })
}

export interface DeploymentSnapshot {
  id: string
  version: string
  kind: string
  size_bytes: number
  created_at: string
  verified_at: string | null
  integrity: string
}
export interface DeploymentInfo {
  current: string
  previous: string | null
  updated_at: string | null
  status: string | null
  snapshots: DeploymentSnapshot[]
  last_restore: { version: string; kind: string; at: string; status: string } | null
  last_drill: { version: string; at: string; status: string } | null
}

export function fetchDeployment(signal?: AbortSignal) {
  return http.get<DeploymentInfo>('/ops/deployment', { signal })
}

export interface ReleaseInfo {
  version: string
  name: string
  notes: string
  url: string
  checked_at: string
}

export function checkRelease() {
  return http.post<ReleaseInfo>('/ops/deployment/check')
}

export interface JobEntry {
  at: string
  trigger: string
  success: boolean
  detail: string
}

export type BuiltinName = 'checks' | 'certificates' | 'maintenance' | 'webdav' | 'git'
export interface BuiltinJob {
  name: BuiltinName
  title: string
  interval_minutes: number
  preferred_hour: number | null
  available: boolean
  running: boolean
  history: JobEntry[]
}

export type ScheduledHttpJob = Pick<import('./platform').CronJob,
  'id' | 'name' | 'enabled' | 'schedule_type' | 'interval_minutes' | 'daily_hour' | 'daily_minute' | 'last_run_at' | 'last_status' | 'running'>

export function fetchJobs(signal?: AbortSignal) {
  return http.get<{ jobs: BuiltinJob[]; custom: ScheduledHttpJob[] }>('/ops/jobs', { signal })
}

export function runBuiltin(name: BuiltinName) {
  return http.post<{ detail: string }>(`/ops/jobs/${name}/run`, {}, { timeout: 300_000 })
}
