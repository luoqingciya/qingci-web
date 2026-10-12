/**
 * WebAuthn 需要的 base64url ↔ ArrayBuffer 转换。
 *
 * 后端（py_webauthn）用 base64url 传输二进制字段，浏览器 API 需要 ArrayBuffer，
 * 因此这层转换是整条 Passkey 链路里最容易出错的一环，单独抽出以便单测。
 *
 * 注意 base64url 与 base64 的差异：`-`/`_` 代替 `+`/`/`，且省略尾部 `=` 填充。
 */

/** base64url 字符串 → ArrayBuffer */
export function b64urlToBuffer(value: string): ArrayBuffer {
  const padding = '='.repeat((4 - (value.length % 4)) % 4)
  const base64 = (value + padding).replace(/-/g, '+').replace(/_/g, '/')
  const binary = atob(base64)
  const bytes = new Uint8Array(binary.length)
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index)
  }
  return bytes.buffer
}

/** ArrayBuffer → base64url 字符串（无填充） */
export function bufferToB64url(buffer: ArrayBuffer | null | undefined): string {
  if (!buffer) return ''
  const bytes = new Uint8Array(buffer)
  let binary = ''
  for (const byte of bytes) binary += String.fromCharCode(byte)
  return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '')
}
