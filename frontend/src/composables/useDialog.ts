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
import { readonly, ref } from 'vue'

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
  /** 校验：返回错误信息则阻止提交 */
  validate?: (value: string) => string | null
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

/** 队列长度（>1 表示有排队，DialogHost 可显示「还有 N 个」）。 */
export const dialogQueueLength = readonly(queue)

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
