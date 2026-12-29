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
 * 网关返回的 JSON 中二进制字段一律 base64url 编码，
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
