import { http } from './client'
interface Distribution { n: number; mean: number; p75: number | null; p95: number | null; p99: number | null }
export interface PerformanceReport {
  sampled_at: string
  requests: Distribution
  qps: number
  errors: number
  denied: number
  limited: number
  bans: number
  assets: number
  search: Distribution
  series: { at: number; count: number; limited: number; errors: number }[]
  lcp: Distribution
  inp: Distribution
  cls: Distribution
  pool: { size: number; idle: number; max: number }
  database: { unindexed: number; login_bans: number; cert_days: number | null; cert_failures: number } | null
  gateway: { driver: string; active: number | null; timing: { upstream: Distribution; total: Distribution } | null }
  cache: { hits: number; misses: number; evictions: number; bytes: number | null; image_bytes: number | null; ttl: number }
}
export const fetchPerformance = (signal: AbortSignal) => http.get<PerformanceReport>('/ops/performance', { signal })
