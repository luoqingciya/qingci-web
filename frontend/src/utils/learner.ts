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

export function getLearnerKey(
  storage: LearnerStorage | null = typeof localStorage === 'undefined' ? null : localStorage,
): string {
  if (storage) {
    try {
      const existing = storage.getItem(LEARNER_KEY)
      if (existing && LEARNER_KEY_PATTERN.test(existing)) return existing
      const created = crypto.randomUUID()
      storage.setItem(LEARNER_KEY, created)
      return created
    } catch {
      // 隐私模式 / 配额满：回落到本次会话内的随机值（刷新后错题归属会变，
      // 但答题本身不受影响——错题本不该成为答题的阻碍）
    }
  }
  return crypto.randomUUID()
}
