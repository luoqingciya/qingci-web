const PEM_MAX_BYTES = 256 * 1024
const PEM_CERT_BLOCK_RE = /-----BEGIN CERTIFICATE-----[\s\S]*?-----END CERTIFICATE-----/g
const PEM_KEY_BLOCK_RE = /-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z0-9 ]*PRIVATE KEY-----/
const PEM_GENERIC_NAMES = new Set([
  'fullchain',
  'cert',
  'certificate',
  'chain',
  'privkey',
  'private',
  'key',
])

export type PemTarget = 'auto' | 'fullchain' | 'privkey'

export function suggestedPemName(filename: string) {
  const stem = filename.replace(/\.(pem|crt|cer|key|txt)$/i, '').trim()
  return PEM_GENERIC_NAMES.has(stem.toLowerCase()) ? '' : stem
}

/** 识别 PEM 文本块，证书有效性及密钥配对由上传接口检查。 */
export async function readPem(file: File, target: PemTarget) {
  if (file.size > PEM_MAX_BYTES) {
    throw new Error(`「${file.name}」文件过大（超过 256 KB），请确认选择的是 PEM 文本文件`)
  }
  const text = await file.text()
  if (text.includes('\0')) {
    throw new Error('请上传文本格式的 PEM / CRT / KEY 文件（不支持二进制 DER / PFX）')
  }
  const fullchain = text.match(PEM_CERT_BLOCK_RE)?.join('\n')
  const privkey = text.match(PEM_KEY_BLOCK_RE)?.[0]
  if (target === 'fullchain' && !fullchain) {
    throw new Error(`「${file.name}」未检测到 -----BEGIN CERTIFICATE----- 内容`)
  }
  if (target === 'privkey' && !privkey) {
    throw new Error(`「${file.name}」未检测到有效的私钥 PEM 内容`)
  }
  return {
    fullchain: target !== 'privkey' ? fullchain : undefined,
    privkey: target !== 'fullchain' ? privkey : undefined,
  }
}
