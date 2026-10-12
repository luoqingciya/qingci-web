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

export interface ApiEnvelope<T> {
  code: number
  message: string
  data: T
  detail?: unknown
}

/** 网络层失败的伪业务码 */
export const NETWORK_ERROR_CODE = -1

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

const instance = axios.create({
  baseURL: import.meta.env.VITE_API_BASE ?? '/api',
  timeout: 15000,
  // 会话依赖 HttpOnly Cookie，必须携带凭证
  withCredentials: true,
})

instance.interceptors.response.use(
  (response) => response,
  (error: AxiosError<ApiEnvelope<unknown>>) => {
    const body = error.response?.data
    if (body && typeof body.code === 'number' && body.code !== 0) {
      return Promise.reject(
        new ApiError(body.message || '请求失败', body.code, {
          detail: body.detail,
          status: error.response?.status,
        }),
      )
    }
    return Promise.reject(
      new ApiError(error.message || '网络异常，请稍后重试', NETWORK_ERROR_CODE, {
        status: error.response?.status,
      }),
    )
  },
)

export async function request<T>(config: AxiosRequestConfig): Promise<T> {
  const response = await instance.request<ApiEnvelope<T>>(config)
  const body = response.data

  if (!body || typeof body.code !== 'number') {
    throw new ApiError('响应格式不符合约定', NETWORK_ERROR_CODE, {
      status: response.status,
    })
  }
  if (body.code !== 0) {
    throw new ApiError(body.message || '请求失败', body.code, {
      detail: body.detail,
      status: response.status,
    })
  }
  return body.data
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
