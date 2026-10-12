/**
 * WebAuthn 浏览器封装（规划书 13.1 的 usePasskey）。
 *
 * 后端返回的选项是 py_webauthn 的 JSON 形式，二进制字段为 base64url 字符串；
 * 浏览器 API 需要 ArrayBuffer，因此这里负责两个方向的转换。
 */
import type {
  AuthenticationOptionsJSON,
  AuthenticationResponseJSON,
  PublicKeyCredentialDescriptorJSON,
  RegistrationOptionsJSON,
  RegistrationResponseJSON,
} from '../api/types'
import { b64urlToBuffer, bufferToB64url } from '../utils/base64url'

function toDescriptor(
  item: PublicKeyCredentialDescriptorJSON,
): PublicKeyCredentialDescriptor {
  return {
    id: b64urlToBuffer(item.id),
    type: 'public-key',
    transports: item.transports as AuthenticatorTransport[] | undefined,
  }
}

/** 当前环境是否支持 WebAuthn。 */
export function isWebAuthnAvailable(): boolean {
  return (
    typeof window !== 'undefined' &&
    typeof window.PublicKeyCredential !== 'undefined' &&
    typeof navigator !== 'undefined' &&
    Boolean(navigator.credentials)
  )
}

/** 触发注册（navigator.credentials.create），返回可回传后端的结构。 */
export async function createPasskey(
  options: RegistrationOptionsJSON,
): Promise<RegistrationResponseJSON> {
  if (!isWebAuthnAvailable()) {
    throw new Error('当前浏览器不支持 Passkey，请更换浏览器或使用 TOTP 登录')
  }

  const publicKey: PublicKeyCredentialCreationOptions = {
    challenge: b64urlToBuffer(options.challenge),
    rp: { id: options.rp.id, name: options.rp.name },
    user: {
      id: b64urlToBuffer(options.user.id),
      name: options.user.name,
      displayName: options.user.displayName,
    },
    pubKeyCredParams:
      options.pubKeyCredParams as PublicKeyCredentialParameters[],
    timeout: options.timeout,
    attestation: (options.attestation ?? 'none') as AttestationConveyancePreference,
    authenticatorSelection:
      options.authenticatorSelection as AuthenticatorSelectionCriteria | undefined,
    excludeCredentials: options.excludeCredentials?.map(toDescriptor),
  }

  const credential = (await navigator.credentials.create({
    publicKey,
  })) as PublicKeyCredential | null
  if (!credential) throw new Error('未完成 Passkey 注册')

  const response = credential.response as AuthenticatorAttestationResponse
  const result: RegistrationResponseJSON = {
    id: credential.id,
    rawId: bufferToB64url(credential.rawId),
    type: credential.type,
    response: {
      clientDataJSON: bufferToB64url(response.clientDataJSON),
      attestationObject: bufferToB64url(response.attestationObject),
    },
    clientExtensionResults: credential.getClientExtensionResults() as Record<
      string,
      unknown
    >,
  }

  // getTransports 并非所有浏览器都实现，缺失时后端也能正常校验
  const transports = response.getTransports?.()
  if (transports?.length) result.response.transports = transports

  return result
}

/** 触发断言（navigator.credentials.get），返回可回传后端的结构。 */
export async function getAssertion(
  options: AuthenticationOptionsJSON,
): Promise<AuthenticationResponseJSON> {
  if (!isWebAuthnAvailable()) {
    throw new Error('当前浏览器不支持 Passkey，请更换浏览器')
  }

  const publicKey: PublicKeyCredentialRequestOptions = {
    challenge: b64urlToBuffer(options.challenge),
    rpId: options.rpId,
    timeout: options.timeout,
    allowCredentials: options.allowCredentials?.map(toDescriptor),
    userVerification:
      options.userVerification as UserVerificationRequirement | undefined,
  }

  const credential = (await navigator.credentials.get({
    publicKey,
  })) as PublicKeyCredential | null
  if (!credential) throw new Error('未完成 Passkey 验证')

  const response = credential.response as AuthenticatorAssertionResponse
  return {
    id: credential.id,
    rawId: bufferToB64url(credential.rawId),
    type: credential.type,
    response: {
      clientDataJSON: bufferToB64url(response.clientDataJSON),
      authenticatorData: bufferToB64url(response.authenticatorData),
      signature: bufferToB64url(response.signature),
      userHandle: response.userHandle
        ? bufferToB64url(response.userHandle)
        : null,
    },
    clientExtensionResults: credential.getClientExtensionResults() as Record<
      string,
      unknown
    >,
  }
}

/**
 * 把 WebAuthn 抛出的 DOMException 转成可读中文。
 *
 * 用户主动取消是最常见的情况，单独识别以免显示成技术错误。
 */
export function describePasskeyError(error: unknown): string {
  if (error instanceof DOMException) {
    if (error.name === 'NotAllowedError') {
      return '操作被取消或超时，请重试'
    }
    if (error.name === 'InvalidStateError') {
      return '该设备已注册过 Passkey，请直接登录'
    }
    if (error.name === 'NotSupportedError') {
      return '当前设备或浏览器不支持该 Passkey 类型'
    }
    return `Passkey 操作失败：${error.name}`
  }
  return error instanceof Error ? error.message : 'Passkey 操作失败'
}
