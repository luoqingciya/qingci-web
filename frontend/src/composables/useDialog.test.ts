import { describe, expect, it } from 'vitest'

import {
  activeDialog,
  isDialogConfirmDisabled,
  settleDialog,
  useDialog,
  validateDialogFields,
} from './useDialog'
import { useStepUp } from './useStepUp'

describe('useDialog / Step-Up 二选一校验', () => {
  it('requireAnyField 时只填任一字段即可提交', () => {
    const options = {
      requireAnyField: true,
      fields: [
        { key: 'password', optional: true },
        { key: 'totp_code', optional: true },
      ],
    }

    expect(isDialogConfirmDisabled(options, { password: '', totp_code: '' })).toBe(true)
    expect(validateDialogFields(options, { password: '', totp_code: '' })).toEqual({
      password: '请至少填写一项',
    })

    expect(isDialogConfirmDisabled(options, { password: 'secret', totp_code: '' })).toBe(false)
    expect(validateDialogFields(options, { password: 'secret', totp_code: '' })).toEqual({})

    expect(isDialogConfirmDisabled(options, { password: '', totp_code: '123456' })).toBe(false)
    expect(validateDialogFields(options, { password: '', totp_code: '123456' })).toEqual({})
  })

  it('普通单字段仍拒绝空白提交', () => {
    const options = {
      fields: [{ key: 'value' }],
    }
    expect(isDialogConfirmDisabled(options, { value: '  ' })).toBe(true)
    expect(validateDialogFields(options, { value: '  ' })).toEqual({ value: '不能为空' })
  })

  it('useStepUp 弹出带 requireAnyField 的双框并只返回填写的凭据', async () => {
    const stepUp = useStepUp()
    const pending = stepUp.request('删除 Passkey')

    expect(activeDialog.value?.options.requireAnyField).toBe(true)
    expect(activeDialog.value?.options.fields?.map((f) => f.key)).toEqual([
      'password',
      'totp_code',
    ])

    settleDialog({ password: '', totp_code: '654321' })
    expect(await pending).toEqual({ totp_code: '654321' })
  })

  it('useDialog confirm / promptOne 保持原有行为', async () => {
    const dialog = useDialog()
    const p = dialog.promptOne({ title: '改名', value: '旧名' })
    expect(activeDialog.value?.options.fields?.[0].optional).toBeUndefined()
    settleDialog({ value: '新名' })
    expect(await p).toBe('新名')
  })
})
