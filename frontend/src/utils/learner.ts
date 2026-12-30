/**
 * 匿名学习者标识：错题本的归属键。
 *
 * 刷题无登录、无学号，错题本需要一个「谁」的归属——用浏览器本地随机
 * UUID 充当**设备**身份：可跨会话持久（错题不再因清缓存丢失），
 * 又不含任何个人信息（泄露最多丢错题记录）。
 */

const LEARNER_KEY = 'qingci:learner-key'

/** 允许注入存储，便于在 Node 测试环境单测。 */
export interface LearnerStorage {
  getItem(key: string): string | null
  setItem(key: string, value: string): void
}

/** 前后端共用的 learner_key 校验规则（长度 8–64，字母数字连字符）。 */
export const LEARNER_KEY_PATTERN = /^[A-Za-z0-9-]{8,64}$/

// 普通 HTTP 站点和部分旧版 WebView 没有 randomUUID，仍能用 getRandomValues。
function newKey(): string {
  if (typeof crypto.randomUUID === 'function') return crypto.randomUUID()
  const bytes = crypto.getRandomValues(new Uint8Array(16))
  bytes[6] = (bytes[6]! & 0x0f) | 0x40
  bytes[8] = (bytes[8]! & 0x3f) | 0x80
  const hex = Array.from(bytes, b => b.toString(16).padStart(2, '0')).join('')
  return [hex.slice(0, 8), hex.slice(8, 12), hex.slice(12, 16), hex.slice(16, 20), hex.slice(20)].join('-')
}

let temporaryKey: string | undefined

export function getLearnerKey(storage?: LearnerStorage | null): string {
  try {
    // 隐私模式下，读取 localStorage 属性本身也可能抛出异常。
    const local = storage === undefined ? globalThis.localStorage : storage
    if (local) {
      const existing = local.getItem(LEARNER_KEY)
      if (existing && LEARNER_KEY_PATTERN.test(existing)) return existing
      const created = temporaryKey ?? newKey()
      local.setItem(LEARNER_KEY, created)
      return created
    }
  } catch {
    // 无法持久化时，在当前页面内复用同一标识。
  }
  return temporaryKey ??= newKey()
}
