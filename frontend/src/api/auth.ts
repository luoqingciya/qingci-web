/** 认证 API（规划书第六章）。 */
import { http } from './client'
import type {
  AuthenticationOptionsJSON,
  AuthenticationResponseJSON,
  LoginFinishResult,
  LoginSession,
  PasskeyCredential,
  RegistrationOptionsJSON,
  RegistrationResponseJSON,
  SessionUser,
  SetupStatus,
  TotpSetupResult,
} from './types/auth'

// ---------------- 初始化 ----------------

export function fetchSetupStatus(): Promise<SetupStatus> {
  return http.get<SetupStatus>('/auth/setup/status')
}

export function createAccount(payload: {
  username: string
  display_name: string
  password: string
  setup_token?: string
}): Promise<SessionUser> {
  return http.post<SessionUser>('/auth/setup', payload)
}

// ---------------- 密码登录（公开） ----------------

export function loginWithPassword(payload: { password: string }): Promise<LoginFinishResult> {
  return http.post<LoginFinishResult>('/auth/password/login', payload)
}

/**
 * 修改密码。
 *
 * 已设密码的账号必须给 `current_password` 或（已绑 TOTP 时）`totp_code`；
 * 未设密码的历史账号可直接设置。
 */
export function changePassword(payload: {
  new_password: string
  current_password?: string
  totp_code?: string
}): Promise<{ sessions_revoked: number }> {
  return http.post<{ sessions_revoked: number }>('/auth/password/change', payload)
}

// ---------------- Passkey 注册（需登录） ----------------

/**
 * 敏感操作的二次身份复核凭据（对应后端 `require_step_up`）。
 *
 * 二选一：密码，或 TOTP 动态码。删除 / 新增 Passkey、关闭 2FA、重发恢复码
 * 都必须带上它——只凭会话不足以证明是本人。
 */
export interface StepUpCredential {
  password?: string
  totp_code?: string
}

/** 补注册第二枚起的 Passkey 需要 `credential`；首枚不需要（后端会忽略）。 */
export function beginPasskeyRegistration(credential?: StepUpCredential): Promise<{
  publicKey: RegistrationOptionsJSON
  state: string
}> {
  return http.post('/auth/passkey/register/begin', credential ?? null)
}

export function finishPasskeyRegistration(payload: {
  credential: RegistrationResponseJSON
  state: string
  device_name: string
}): Promise<{ credential_id: string; device_name: string; transports: string[] }> {
  return http.post('/auth/passkey/register/finish', payload)
}

export function fetchPasskeys(): Promise<PasskeyCredential[]> {
  return http.get<PasskeyCredential[]>('/auth/passkey/credentials')
}

export function renamePasskey(credentialId: string, name: string): Promise<null> {
  return http.patch<null>(
    `/auth/passkey/credentials/${encodeURIComponent(credentialId)}`,
    { name },
  )
}

export function deletePasskey(
  credentialId: string,
  credential?: StepUpCredential,
): Promise<null> {
  // DELETE 带 body：axios 用 `data` 传（`params` 会拼进 URL，
  // 密码进 URL 就会落到 nginx access_log 里）
  return http.delete<null>(
    `/auth/passkey/credentials/${encodeURIComponent(credentialId)}`,
    { data: credential ?? {} },
  )
}

// ---------------- Passkey 登录（公开） ----------------

export function beginPasskeyLogin(): Promise<{
  publicKey: AuthenticationOptionsJSON
  state: string
}> {
  return http.post('/auth/passkey/login/begin')
}

export function finishPasskeyLogin(payload: {
  credential: AuthenticationResponseJSON
  state: string
}): Promise<LoginFinishResult> {
  return http.post('/auth/passkey/login/finish', payload)
}

// ---------------- TOTP ----------------

export function beginTotpSetup(): Promise<TotpSetupResult> {
  return http.post<TotpSetupResult>('/auth/totp/setup')
}

export function confirmTotp(code: string): Promise<{
  recovery_codes: string[]
  recovery_codes_notice: string
}> {
  return http.post('/auth/totp/confirm', { code })
}

export function verifyTotp(
  pendingToken: string,
  code: string,
): Promise<{ status: string; username: string; display_name: string }> {
  return http.post('/auth/totp/verify', {
    pending_token: pendingToken,
    code,
  })
}

export function disableTotp(credential?: StepUpCredential): Promise<null> {
  return http.post<null>('/auth/totp/disable', credential ?? {})
}

// ---------------- 恢复码 ----------------

export function verifyRecoveryCode(
  pendingToken: string,
  code: string,
): Promise<{
  status: string
  username: string
  display_name: string
  recovery_codes_remaining: number
}> {
  return http.post('/auth/recovery/verify', {
    pending_token: pendingToken,
    code,
  })
}

export function regenerateRecoveryCodes(credential?: StepUpCredential): Promise<{
  recovery_codes: string[]
  recovery_codes_notice: string
}> {
  return http.post('/auth/recovery/regenerate', credential ?? {})
}

// ---------------- 会话 ----------------

export function fetchMe(): Promise<SessionUser> {
  return http.get<SessionUser>('/auth/me')
}

export function logout(): Promise<null> {
  return http.post<null>('/auth/logout')
}

/** 列出已登录的设备（会话）。 */
export function fetchSessions(): Promise<{ items: LoginSession[] }> {
  return http.get<{ items: LoginSession[] }>('/auth/sessions')
}

/**
 * 撤销指定设备的登录。
 * 当前这台设备不能走这里（后端会拒），退出当前设备用 `logout`。
 */
export function revokeSession(sessionId: number): Promise<null> {
  return http.delete<null>(`/auth/sessions/${sessionId}`)
}

/** 一键下线除当前设备外的其他所有登录会话。 */
export function revokeOtherSessions(): Promise<{ revoked: number }> {
  return http.delete<{ revoked: number }>('/auth/sessions')
}
