/**
 * 全局对话框（替代 `window.confirm` / `window.prompt` / `window.alert`）。
 *
 * **为什么要自建**：原生弹窗是浏览器 chrome 画的，样式与站点完全脱节——
 * 深色主题下弹出一块系统白框，且阻塞主线程、无法定制文案与按钮。
 *
 * **用法**（在任意组件里）：
 * ```ts
 * const dialog = useDialog()
 * if (!(await dialog.confirm({ title: '删除这条笔记？', tone: 'danger' }))) return
 * const name = await dialog.prompt({ title: '新分类名称' })
 * await dialog.alert({ message: '操作失败' })
 * ```
 *
 * 这里只放**状态与请求**，真正的渲染在 `components/DialogHost.vue`（挂在 App 根部，
 * 全站唯一实例）。这样对话框不会被组件树层级、`overflow` 裁剪或 z-index 打架影响。
 */
import { computed, readonly, ref } from 'vue'

export type DialogTone = 'default' | 'danger' | 'warn'

export interface DialogField {
  /** 结果里取值的键名 */
  key: string
  /** 输入框标签 */
  label?: string
  /** 占位文字 */
  placeholder?: string
  /** 初始值 */
  value?: string
  /** 多行输入 */
  multiline?: boolean
  /**
   * 密码型输入：渲染成 `type="password"` 且默认 `autocomplete="one-time-code"`。
   *
   * 「敏感操作二次验证」要在这里输密码或动态码，明文显示不合适。
   */
  secret?: boolean
  /** 输入模式（数字键盘 / 限制 6 位验证码等），透传给 `<input inputmode>` */
  inputmode?: 'numeric' | 'text'
  /** 最大长度 */
  maxlength?: number
  /** 可选字段：不填也不阻断提交 */
  optional?: boolean
  /** 校验：返回错误信息则阻止提交 */
  validate?: (value: string) => string | null
}

export interface DialogValidationOptions {
  readonly fields?: readonly Readonly<DialogField>[]
  readonly requireChange?: boolean
  readonly requireAnyField?: boolean
}

/** 计算弹窗确认按钮是否应禁用（供 DialogHost 与单测共用）。 */
export function isDialogConfirmDisabled(
  options: DialogValidationOptions | null,
  values: Record<string, string>,
): boolean {
  if (!options) return false
  const fields = options.fields ?? []
  if (
    options.requireChange &&
    fields.length > 0 &&
    fields.every((field) => (values[field.key] ?? '') === (field.value ?? ''))
  ) {
    return true
  }
  if (!fields.length) return false
  if (options.requireAnyField) {
    return fields.every((field) => !(values[field.key] ?? '').trim())
  }
  return fields.some(
    (field) => !field.multiline && !field.optional && !(values[field.key] ?? '').trim(),
  )
}

/** 校验弹窗字段并返回 `{ key: errorMessage }` 映射（供 DialogHost 与单测共用）。 */
export function validateDialogFields(
  options: DialogValidationOptions | null,
  values: Record<string, string>,
): Record<string, string> {
  const fields = options?.fields ?? []
  const errors: Record<string, string> = {}
  const requireAny = Boolean(options?.requireAnyField)
  if (requireAny && fields.length && fields.every((f) => !(values[f.key] ?? '').trim())) {
    errors[fields[0].key] = '请至少填写一项'
    return errors
  }
  for (const field of fields) {
    const value = values[field.key] ?? ''
    if (!field.multiline && !field.optional && !requireAny && !value.trim()) {
      errors[field.key] = '不能为空'
      continue
    }
    const message = field.validate?.(value)
    if (message) errors[field.key] = message
  }
  return errors
}

export interface DialogOptions {
  /** 标题。confirm/prompt/alert 必填，title 会作为 aria 名称。 */
  title: string
  /** 正文说明，支持纯文本（不解析 HTML）。 */
  message?: string
  /** 确认按钮文案 */
  confirmText?: string
  /** 取消按钮文案 */
  cancelText?: string
  /** 视觉与语义倾向 */
  tone?: DialogTone
  /** 输入字段（prompt / 表单型确认） */
  fields?: DialogField[]
  /** 确认按钮是否在无改动时禁用 */
  requireChange?: boolean
  /** 多字段表单「至少填一项」即可提交（不要求全部非空） */
  requireAnyField?: boolean
}

/** confirm 类：点击确认返回 true，取消或 Esc 返回 false。 */
export interface ConfirmOptions extends DialogOptions {
  fields?: never
}

/** prompt 类：返回字段值的映射，取消返回 null。 */
export interface PromptOptions extends DialogOptions {
  fields: DialogField[]
}

interface QueueItem {
  options: DialogOptions
  /** 'confirm' 只关心 true/false；'form' 返回字段值；'alert' 返回 true */
  kind: 'confirm' | 'form' | 'alert'
  resolve: (value: unknown) => void
}

const queue = ref<QueueItem[]>([])
const current = ref<QueueItem | null>(null)

function enqueue(item: QueueItem): void {
  queue.value = [...queue.value, item]
  pump()
}

function pump(): void {
  if (current.value || queue.value.length === 0) return
  const [next, ...rest] = queue.value
  queue.value = rest
  current.value = next
}

/** 由 DialogHost 在用户操作后调用，结算当前对话框并推进队列。 */
export function settleDialog(result: unknown): void {
  const item = current.value
  if (!item) return
  current.value = null
  item.resolve(result)
  pump()
}

/** 当前待展示的对话框（供 DialogHost 渲染）。 */
export const activeDialog = readonly(current)

/**
 * 队列中**尚未展示**的对话框数量（>0 表示有排队，DialogHost 会显示「还有 N 个」）。
 *
 * 导出的是长度而不是数组本身：早期实现直接导出 ``readonly(queue)``，
 * 模板里写 ``dialogQueueLength > 0`` 时数组被转成字符串比较，恒为 ``false``，
 * 排队提示永远不出现。
 */
export const dialogQueueLength = computed(() => queue.value.length)

export function useDialog() {
  function confirm(options: ConfirmOptions): Promise<boolean> {
    return new Promise((resolve) => {
      enqueue({ options, kind: 'confirm', resolve: (v) => resolve(v === true) })
    })
  }

  function alert(options: DialogOptions): Promise<void> {
    return new Promise((resolve) => {
      enqueue({ options, kind: 'alert', resolve: () => resolve() })
    })
  }

  /** 表单 / 输入弹窗。取消返回 null，确认返回 `{ key: value }`。 */
  function prompt(options: PromptOptions): Promise<Record<string, string> | null> {
    return new Promise((resolve) => {
      enqueue({ options, kind: 'form', resolve: (v) => resolve((v as Record<string, string>) ?? null) })
    })
  }

  /** 单字段快捷输入（最常用的一档）。 */
  async function promptOne(options: ConfirmOptions & { label?: string; placeholder?: string; value?: string; validate?: (v: string) => string | null }): Promise<string | null> {
    const result = await prompt({
      ...options,
      fields: [
        {
          key: 'value',
          label: options.label,
          placeholder: options.placeholder,
          value: options.value,
          validate: options.validate,
        },
      ],
    })
    return result ? result.value : null
  }

  return { confirm, alert, prompt, promptOne }
}
