/**
 * HTTP 客户端。
 *
 * 统一解包后端 `{code, message, data}` 约定：
 * - `code === 0` 时直接返回 `data`，调用方拿到的就是业务数据；
 * - `code !== 0` 时抛 `ApiError`，携带业务码与 detail；
 * - 网络层错误同样归一为 `ApiError`（code = -1）。
 *
 * 因此组件与 store 里不需要判断 code，也不需要 try/catch 解包。
 */
import axios, { type AxiosError, type AxiosRequestConfig } from 'axios'
import { apiBase } from './base'

export interface ApiEnvelope<T> {
  code: number
  message: string
  data: T
  detail?: unknown
}

/** 网络层失败的伪业务码 */
export const NETWORK_ERROR_CODE = -1

/** 未登录 / 会话过期：需要全局跳登录页 */
const SESSION_INVALID_CODES = new Set([20000, 20006])

/** 默认超时：普通接口 15 秒足够。 */
export const DEFAULT_TIMEOUT_MS = 15_000
/**
 * 长任务超时：AI 生成、文件上传、Excel 导入/导出。
 *
 * 后端 ``AI_TIMEOUT`` 是 30 秒，导入大文件与生成 PDF 报告更慢；沿用 15 秒
 * 会让正常请求在前端被提前掐断，用户看到「网络异常」而后端其实成功了。
 */
export const LONG_TIMEOUT_MS = 90_000

type SessionInvalidHandler = () => void
let sessionInvalidHandler: SessionInvalidHandler | null = null

/**
 * 注册「会话已失效」的全局处理（登录态被清、跳登录页）。
 *
 * 用回调而不是直接 import store：client 是 store 的依赖，反向引用会形成环。
 */
export function onSessionInvalid(handler: SessionInvalidHandler): void {
  sessionInvalidHandler = handler
}

export class ApiError extends Error {
  readonly code: number
  readonly detail?: unknown
  readonly status?: number

  constructor(
    message: string,
    code: number,
    options: { detail?: unknown; status?: number } = {},
  ) {
    super(message)
    this.name = 'ApiError'
    this.code = code
    this.detail = options.detail
    this.status = options.status
  }
}

export const API_BASE = apiBase(import.meta.env.VITE_API_BASE)

const instance = axios.create({
  baseURL: API_BASE,
  timeout: DEFAULT_TIMEOUT_MS,
  // 会话依赖 HttpOnly Cookie，必须携带凭证
  withCredentials: true,
})

/** 认证接口自己会处理 20000/20006（登录页要展示原因），不触发全局跳转。 */
function isAuthEndpoint(url: string | undefined): boolean {
  return Boolean(url && url.startsWith('/auth/'))
}

function notifySessionInvalid(url: string | undefined, code: number): void {
  if (!SESSION_INVALID_CODES.has(code) || isAuthEndpoint(url) || !sessionInvalidHandler) return
  sessionInvalidHandler()
}

export function requestFailureMessage(status?: number, code?: string): string {
  if (code === 'ECONNABORTED' || code === 'ETIMEDOUT' || status === 408 || status === 504)
    return '请求超时，请稍后重试。'
  if (status === 401) return '登录已过期，请重新登录。'
  if (status === 403) return '没有权限执行此操作。'
  if (status === 404) return '未找到请求的内容。'
  if (status === 413) return '上传的文件过大，请减小文件后重试。'
  if (status === 429) return '操作过于频繁，请稍后重试。'
  if (status && status >= 500) return '服务暂时不可用，请稍后重试。'
  return status ? '请求失败，请检查输入后重试。' : '无法连接到服务，请检查网络后重试。'
}

instance.interceptors.response.use(
  (response) => response,
  (error: AxiosError<ApiEnvelope<unknown>>) => {
    const body = error.response?.data
    const id = error.response?.headers?.['x-request-id']
    const trace = (error.response?.status ?? 0) >= 500 && typeof id === 'string' && /^[a-zA-Z0-9_-]{20,32}$/.test(id)
      ? '（请求编号 ' + id + '）' : ''
    if (body && typeof body.code === 'number' && body.code !== 0) {
      notifySessionInvalid(error.config?.url, body.code)
      return Promise.reject(
        new ApiError((body.message || '请求失败') + trace, body.code, {
          detail: body.detail,
          status: error.response?.status,
        }),
      )
    }
    return Promise.reject(
      new ApiError(requestFailureMessage(error.response?.status, error.code) + trace, NETWORK_ERROR_CODE, {
        status: error.response?.status,
      }),
    )
  },
)

export async function request<T>(config: AxiosRequestConfig): Promise<T> {
  const response = await instance.request<ApiEnvelope<T>>(config)
  const body = response.data

  if (!body || typeof body.code !== 'number') {
    throw new ApiError('服务返回异常，请稍后重试。', NETWORK_ERROR_CODE, {
      status: response.status,
    })
  }
  if (body.code !== 0) {
    notifySessionInvalid(config.url, body.code)
    throw new ApiError(body.message || '请求失败', body.code, {
      detail: body.detail,
      status: response.status,
    })
  }
  return body.data
}

/** 过滤掉空查询参数，避免把 `category=` 这类空值发给后端。 */
export function toParams(query: object): Record<string, unknown> {
  return Object.fromEntries(
    Object.entries(query).filter(
      ([, value]) => value !== undefined && value !== null && value !== '',
    ),
  )
}

export const http = {
  get: <T>(url: string, config?: AxiosRequestConfig) =>
    request<T>({ ...config, url, method: 'GET' }),
  post: <T>(url: string, data?: unknown, config?: AxiosRequestConfig) =>
    request<T>({ ...config, url, method: 'POST', data }),
  put: <T>(url: string, data?: unknown, config?: AxiosRequestConfig) =>
    request<T>({ ...config, url, method: 'PUT', data }),
  patch: <T>(url: string, data?: unknown, config?: AxiosRequestConfig) =>
    request<T>({ ...config, url, method: 'PATCH', data }),
  delete: <T>(url: string, config?: AxiosRequestConfig) =>
    request<T>({ ...config, url, method: 'DELETE' }),
}
