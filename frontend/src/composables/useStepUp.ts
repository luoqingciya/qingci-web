/**
 * 敏感操作的身份复核（Step-Up）。
 *
 * 与后端 `require_step_up` 对应：关闭 2FA、重发恢复码、增删 Passkey 时，
 * 只凭会话不够——会话一旦被劫持（XSS、共享设备、Cookie 泄漏），攻击者第一件事
 * 就是补一枚自己的 Passkey，之后即使改了密码也依然进得来。
 *
 * 交互上只问一次：一个对话框里同时给「密码」和「动态码」两个框，填哪个都行。
 * 不拆成两步是因为很多人记不住密码但有验证器 App（反之亦然），
 * 强行二选一等于逼用户走一条自己走不通的路。
 */
import type { StepUpCredential } from '../api/auth'
import { useDialog } from './useDialog'
import { useToast } from './useToast'

export function useStepUp() {
  const dialog = useDialog()
  const toast = useToast()

  /**
   * 弹出复核对话框。
   *
   * @param action 动作的人类可读名称，如「关闭两步验证」，会出现在提示语里
   * @returns 通过时返回凭据；用户取消或两项都没填则返回 `null`
   */
  async function request(action: string): Promise<StepUpCredential | null> {
    const values = await dialog.prompt({
      title: '确认是你本人',
      message: `「${action}」属于敏感操作，请再验证一次身份。`,
      confirmText: '验证并继续',
      cancelText: '取消',
      tone: 'danger',
      requireAnyField: true,
      fields: [
        {
          key: 'password',
          label: '当前密码',
          placeholder: '密码',
          secret: true,
          maxlength: 128,
          optional: true,
        },
        {
          key: 'totp_code',
          label: '验证器动态码（与密码二选一）',
          placeholder: '6 位数字',
          secret: true,
          inputmode: 'numeric',
          maxlength: 8,
          optional: true,
        },
      ],
    })
    if (!values) return null

    const password = (values.password ?? '').trim()
    const totpCode = (values.totp_code ?? '').trim()
    if (!password && !totpCode) {
      toast.error('请填写密码或动态码')
      return null
    }
    return password ? { password } : { totp_code: totpCode }
  }

  return { request }
}
