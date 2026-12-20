<script setup lang="ts">
/**
 * 后台远程终端（WebSSH）。
 *
 * - 支持即连即用（临时输入主机/端口/用户名/密码或私钥，不落库）；
 * - 支持常用主机书签（后端使用 FERNET_KEY 加密存储凭据，前端不回显明文）；
 * - 基于 @xterm/xterm + @xterm/addon-fit 实现完整 PTY 终端与自适应缩放。
 */
import '@xterm/xterm/css/xterm.css'

import { FitAddon } from '@xterm/addon-fit'
import { Terminal, type ITheme } from '@xterm/xterm'
import { computed, nextTick, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { onBeforeRouteLeave } from 'vue-router'

import {
  clearSshFingerprint,
  createSshHost,
  deleteSshHost,
  fetchSshHosts,
  issueSshTicket,
  pinSshFingerprint,
  shellWsUrl,
  updateSshHost,
  type SshAuthType,
  type SshHost,
} from '../../api/shell'
import AdminNav from '../../components/AdminNav.vue'
import ContentPage from '../../components/ContentPage.vue'
import SelectField, { type SelectOption } from '../../components/SelectField.vue'
import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
import { useToast } from '../../composables/useToast'

type ConnState = 'idle' | 'connecting' | 'connected'

const dialog = useDialog()
const toast = useToast()

const hosts = ref<SshHost[]>([])
const hostSearch = ref('')
const hostError = ref('')
const visibleHosts = computed(() => {
  const query = hostSearch.value.trim().toLowerCase()
  return hosts.value.filter(item =>
    [item.name, item.username + '@' + item.host + ':' + item.port].some(value => value.toLowerCase().includes(query)))
})
const loadingHosts = ref(true)
const savingHost = ref(false)
const deletingHostId = ref<number | null>(null)
const resettingFingerprint = ref(false)
const selectedHostId = ref<number | null>(null)
const formDirty = ref(false)
let hydratingForm = false

const form = reactive({
  name: '',
  host: '',
  port: 22,
  username: 'root',
  auth_type: 'password' as SshAuthType,
  secret: '',
  passphrase: '',
  jump_host_id: null as number | null,
})

const connState = ref<ConnState>('idle')
const connTarget = ref('')
const connFingerprint = ref('')
const connError = ref<string | null>(null)
const isFullscreen = ref(false)

interface TerminalPreset {
  id: string
  label: string
  stageBg: string
  barBg: string
  barFg: string
  swatch: string
  theme: ITheme
}

const TERMINAL_THEMES: TerminalPreset[] = [
  {
    id: 'arch',
    label: 'Arch 极客蓝',
    stageBg: '#0c1017',
    barBg: '#090d13',
    barFg: '#38bdf8',
    swatch: '#1793d1',
    theme: {
      background: '#0c1017',
      foreground: '#d8dee9',
      cursor: '#1793d1',
      cursorAccent: '#0c1017',
      selectionBackground: 'rgba(23, 147, 209, 0.32)',
      black: '#161b26',
      red: '#f7768e',
      green: '#4ade80',
      yellow: '#facc15',
      blue: '#1793d1',
      magenta: '#c084fc',
      cyan: '#22d3ee',
      white: '#d8dee9',
      brightBlack: '#5c6a82',
      brightRed: '#ff899d',
      brightGreen: '#86efac',
      brightYellow: '#fde047',
      brightBlue: '#38bdf8',
      brightMagenta: '#d8b4fe',
      brightCyan: '#67e8f9',
      brightWhite: '#f8fafc',
    },
  },
  {
    id: 'obsidian',
    label: '暗夜曜金',
    stageBg: '#09090b',
    barBg: '#111114',
    barFg: '#a1a1aa',
    swatch: '#d9a441',
    theme: {
      background: '#09090b',
      foreground: '#ececf0',
      cursor: '#d9a441',
      cursorAccent: '#09090b',
      selectionBackground: 'rgba(217, 164, 65, 0.28)',
      black: '#18181b',
      red: '#ef4444',
      green: '#22c55e',
      yellow: '#eab308',
      blue: '#3b82f6',
      magenta: '#a855f7',
      cyan: '#06b6d4',
      white: '#e4e4e7',
      brightBlack: '#71717a',
      brightRed: '#f87171',
      brightGreen: '#4ade80',
      brightYellow: '#facc15',
      brightBlue: '#60a5fa',
      brightMagenta: '#c084fc',
      brightCyan: '#22d3ee',
      brightWhite: '#fafafa',
    },
  },
  {
    id: 'matrix',
    label: '赛博矩阵',
    stageBg: '#020a04',
    barBg: '#06150a',
    barFg: '#4ade80',
    swatch: '#39ff14',
    theme: {
      background: '#020a04',
      foreground: '#39ff14',
      cursor: '#39ff14',
      cursorAccent: '#020a04',
      selectionBackground: 'rgba(57, 255, 20, 0.25)',
      black: '#051408',
      red: '#ff4d6d',
      green: '#39ff14',
      yellow: '#d4ff00',
      blue: '#00e5ff',
      magenta: '#c77dff',
      cyan: '#00f5d4',
      white: '#b7f7c2',
      brightBlack: '#2b5936',
      brightRed: '#ff758f',
      brightGreen: '#70ff54',
      brightYellow: '#eeff41',
      brightBlue: '#5ce1ff',
      brightMagenta: '#e0aaff',
      brightCyan: '#64ffda',
      brightWhite: '#e6ffea',
    },
  },
  {
    id: 'dracula',
    label: '德古拉',
    stageBg: '#282a36',
    barBg: '#21222c',
    barFg: '#bd93f9',
    swatch: '#bd93f9',
    theme: {
      background: '#282a36',
      foreground: '#f8f8f2',
      cursor: '#ff79c6',
      cursorAccent: '#282a36',
      selectionBackground: 'rgba(68, 71, 90, 0.75)',
      black: '#21222c',
      red: '#ff5555',
      green: '#50fa7b',
      yellow: '#f1fa8c',
      blue: '#bd93f9',
      magenta: '#ff79c6',
      cyan: '#8be9fd',
      white: '#f8f8f2',
      brightBlack: '#6272a4',
      brightRed: '#ff6e6e',
      brightGreen: '#69ff94',
      brightYellow: '#ffffa5',
      brightBlue: '#d6acff',
      brightMagenta: '#ff92df',
      brightCyan: '#a4ffff',
      brightWhite: '#ffffff',
    },
  },
  {
    id: 'tokyo',
    label: '东京霓虹',
    stageBg: '#1a1b26',
    barBg: '#16161e',
    barFg: '#7aa2f7',
    swatch: '#7aa2f7',
    theme: {
      background: '#1a1b26',
      foreground: '#c0caf5',
      cursor: '#7dcfff',
      cursorAccent: '#1a1b26',
      selectionBackground: 'rgba(122, 162, 247, 0.28)',
      black: '#15161e',
      red: '#f7768e',
      green: '#9ece6a',
      yellow: '#e0af68',
      blue: '#7aa2f7',
      magenta: '#bb9af7',
      cyan: '#7dcfff',
      white: '#a9b1d6',
      brightBlack: '#414868',
      brightRed: '#ff899d',
      brightGreen: '#b9f27c',
      brightYellow: '#ff9e64',
      brightBlue: '#8db0ff',
      brightMagenta: '#c7a9ff',
      brightCyan: '#a4daff',
      brightWhite: '#c0caf5',
    },
  },
  {
    id: 'solarized-light',
    label: '日光羊皮',
    stageBg: '#fdf6e3',
    barBg: '#eee8d5',
    barFg: '#586e75',
    swatch: '#eee8d5',
    theme: {
      background: '#fdf6e3',
      foreground: '#073642',
      cursor: '#d33682',
      cursorAccent: '#fdf6e3',
      selectionBackground: 'rgba(38, 139, 210, 0.22)',
      black: '#073642',
      red: '#dc322f',
      green: '#859900',
      yellow: '#b58900',
      blue: '#268bd2',
      magenta: '#d33682',
      cyan: '#2aa198',
      white: '#eee8d5',
      brightBlack: '#586e75',
      brightRed: '#cb4b16',
      brightGreen: '#586e75',
      brightYellow: '#657b83',
      brightBlue: '#839496',
      brightMagenta: '#6c71c4',
      brightCyan: '#93a1a1',
      brightWhite: '#fdf6e3',
    },
  },
]

const THEME_STORAGE_KEY = 'qingci_shell_theme'
const FONT_SIZE_STORAGE_KEY = 'qingci_shell_font_size'
const AUTO_COLOR_STORAGE_KEY = 'qingci_shell_auto_color'

function readPreference(key: string) {
  try { return window.localStorage.getItem(key) } catch { return null }
}

function savePreference(key: string, value: string) {
  try { window.localStorage.setItem(key, value) } catch { /* 仅在本次连接中使用 */ }
}

const savedThemeId = readPreference(THEME_STORAGE_KEY)
const activeThemeId = ref(
  TERMINAL_THEMES.some((t) => t.id === savedThemeId) ? (savedThemeId as string) : 'arch',
)
const savedFontSize = Number(readPreference(FONT_SIZE_STORAGE_KEY))
const fontSize = ref(
  Number.isFinite(savedFontSize) && savedFontSize >= 12 && savedFontSize <= 20 ? savedFontSize : 14,
)
const autoColorShell = ref(readPreference(AUTO_COLOR_STORAGE_KEY) !== '0')
const themeMenuOpen = ref(false)
const themeMenuRef = ref<HTMLElement | null>(null)
let colorInjected = false
let colorTimer: number | undefined

/**
 * 注入到当前 Linux Shell 会话的 Arch 风格彩色命令配置：
 * - 前导空格：配合 bash HISTCONTROL=ignorespace/ignoreboth 不写入历史记录；
 * - 仅作用于当前会话内存，不修改远端 .bashrc / .zshrc；
 * - 同时兼容 bash 与 zsh，启用 Arch 双行框线提示符：
 *     ╭─[root@host]─[/path]
 *     ╰─#
 * - 自动输出 Arch 蓝三角 + 远端实时内核/运行时间摘要，并开启 ls/ll/grep/diff 全彩。
 */
const SHELL_COLOR_INIT_CMD = [
  " export COLORTERM=truecolor CLICOLOR=1 LS_COLORS='di=1;36:ln=1;35:so=1;32:pi=33:ex=1;32:bd=1;33:cd=1;33:*.tar=1;31:*.tgz=1;31:*.gz=1;31:*.zip=1;31:*.xz=1;31:*.bz2=1;31:*.log=33:*.conf=36:*.ini=36:*.yml=36:*.yaml=36:*.json=36:*.sh=1;32';",
  " alias ls='ls --color=auto' ll='ls -alFh --color=auto' la='ls -AF --color=auto' grep='grep --color=auto' egrep='egrep --color=auto' fgrep='fgrep --color=auto' diff='diff --color=auto' 2>/dev/null;",
  ' if [ -n "$BASH_VERSION" ]; then PROMPT_COMMAND="";',
  ' if [ "$(id -u)" = "0" ]; then PS1=\'\\[\\e[38;2;23;147;209m\\]╭─[\\[\\e[1;31m\\]\\u\\[\\e[0m\\]@\\[\\e[1;38;2;23;147;209m\\]\\h\\[\\e[38;2;23;147;209m\\]]─[\\[\\e[1;36m\\]\\w\\[\\e[38;2;23;147;209m\\]]\\n╰─\\[\\e[1;31m\\]#\\[\\e[0m\\] \';',
  ' else PS1=\'\\[\\e[38;2;23;147;209m\\]╭─[\\[\\e[1;38;2;56;189;248m\\]\\u\\[\\e[0m\\]@\\[\\e[1;38;2;23;147;209m\\]\\h\\[\\e[38;2;23;147;209m\\]]─[\\[\\e[1;33m\\]\\w\\[\\e[38;2;23;147;209m\\]]\\n╰─\\[\\e[1;38;2;23;147;209m\\]$\\[\\e[0m\\] \'; fi;',
  ' elif [ -n "$ZSH_VERSION" ]; then',
  ' if [ "$(id -u)" = "0" ]; then PROMPT=\'%F{32}╭─[%B%F{196}%n%f%b@%B%F{32}%m%f%b%F{32}]─[%B%F{51}%~%f%b%F{32}]%f\'$\'\\n\'\"%F{32}╰─%B%F{196}#%f%b \";',
  ' else PROMPT=\'%F{32}╭─[%B%F{39}%n%f%b@%B%F{32}%m%f%b%F{32}]─[%B%F{220}%~%f%b%F{32}]%f\'$\'\\n\'\"%F{32}╰─%B%F{39}$%f%b \"; fi; fi;',
  " clear; printf '\\033[1;38;2;23;147;209m   /\\\\\\033[0m     \\033[1;36m%s@%s\\033[0m\\n\\033[1;38;2;23;147;209m  /  \\\\\\033[0m    \\033[90mKernel:\\033[0m %s\\n\\033[1;38;2;23;147;209m /\\\\   \\\\\\033[0m   \\033[90mUptime:\\033[0m %s\\n\\n' \"$(whoami)\" \"$(hostname)\" \"$(uname -sr)\" \"$(uptime -p 2>/dev/null || uptime | sed 's/.*up //;s/,.*//')\"\n",
].join('')

function onDocClick(event: MouseEvent): void {
  if (!themeMenuOpen.value) return
  if (themeMenuRef.value && !themeMenuRef.value.contains(event.target as Node)) {
    themeMenuOpen.value = false
  }
}

function selectTheme(id: string): void {
  activeThemeId.value = id
  themeMenuOpen.value = false
  savePreference(THEME_STORAGE_KEY, id)
  if (term) {
    term.options.theme = activePreset.value.theme
    term.focus()
  }
}

function toggleAutoColorShell(): void {
  autoColorShell.value = !autoColorShell.value
  savePreference(AUTO_COLOR_STORAGE_KEY, autoColorShell.value ? '1' : '0')
  term?.focus()
}

function applyShellColors(): void {
  if (connState.value !== 'connected' || !ws || ws.readyState !== WebSocket.OPEN) {
    toast.error('请先连接终端后再应用彩色命令')
    return
  }
  ws.send(utf8Encoder.encode(SHELL_COLOR_INIT_CMD))
  term?.focus()
  toast.success('已为当前会话开启彩色提示符与命令高亮')
}

const activePreset = computed(
  () => TERMINAL_THEMES.find((t) => t.id === activeThemeId.value) ?? TERMINAL_THEMES[0]!,
)

function adjustFontSize(delta: number): void {
  const next = Math.min(20, Math.max(12, fontSize.value + delta))
  if (next === fontSize.value) return
  fontSize.value = next
  savePreference(FONT_SIZE_STORAGE_KEY, String(next))
  if (term) {
    term.options.fontSize = next
    syncTerminalSize()
    term.focus()
  }
}

const pasteDialog = ref<HTMLDialogElement | null>(null)
const pasteText = ref('')
const pendingLines = computed(() => pasteText.value.split(/\r\n?|\n/).length)
let pasteSocket: WebSocket | null = null

function finishPaste(send = false) {
  const text = pasteText.value
  const target = pasteSocket
  pasteSocket = null
  pasteText.value = ''
  pasteDialog.value?.close()
  if (send && target && target === ws && target.readyState === WebSocket.OPEN) term?.paste(text)
  if (target && target === ws) term?.focus()
}

function requestPaste(text: string, target: WebSocket | null) {
  if (!text || pasteSocket || !target || target !== ws || target.readyState !== WebSocket.OPEN ||
      connState.value !== 'connected') return
  if (!/[\r\n\x1b]/.test(text) && text.length <= 500) {
    term?.paste(text)
    term?.focus()
    return
  }
  pasteText.value = text
  pasteSocket = target
  pasteDialog.value?.showModal()
}

function onPaste(event: ClipboardEvent) {
  event.preventDefault()
  event.stopPropagation()
  requestPaste(event.clipboardData?.getData('text/plain') ?? '', ws)
}

async function pasteToTerminal(): Promise<void> {
  const target = ws
  try {
    requestPaste(await navigator.clipboard.readText(), target)
  } catch {
    toast.error('无法读取剪贴板，请使用系统粘贴快捷键或检查浏览器权限')
  }
}

async function copyTunnelCmd(): Promise<void> {
  const cmd = 'ssh -N -f -R 0.0.0.0:2222:127.0.0.1:22 root@你的云服务器IP'
  try {
    await navigator.clipboard.writeText(cmd)
    toast.success('已复制反向隧道命令')
  } catch {
    toast.error('复制失败，请手动选中复制')
  }
}

const utf8Encoder = new TextEncoder()

const termStageRef = ref<HTMLDivElement | null>(null)
const termMountRef = ref<HTMLDivElement | null>(null)

let term: Terminal | null = null
let fitAddon: FitAddon | null = null
let ws: WebSocket | null = null
let resizeObserver: ResizeObserver | null = null
let pingTimer: number | undefined
let attempt = 0
let connectTimer: number | undefined
let sessionTimer: number | undefined
const elapsed = ref(0)
const sessionDuration = computed(() => {
  const seconds = elapsed.value
  return [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60, seconds % 60]
    .map(n => String(n).padStart(2, '0')).join(':')
})

const selectedHost = computed(
  () => hosts.value.find((h) => h.id === selectedHostId.value) ?? null,
)

/** 可选跳板机：须为已保存凭据的直连主机，且不能选自己 */
const jumpCandidates = computed(() =>
  hosts.value.filter(
    (h) => h.id !== selectedHostId.value && h.jump_host_id === null && h.has_secret,
  ),
)

const authOptions: SelectOption[] = [
  { value: 'password', label: '密码认证', hint: '口令登录' },
  { value: 'key', label: 'SSH 私钥', hint: 'PEM / OpenSSH' },
]

const jumpOptions = computed<SelectOption[]>(() => [
  { value: null, label: '直连（不使用跳板机）' },
  ...jumpCandidates.value.map((jh) => ({
    value: jh.id,
    label: `经由 ${jh.name}`,
    hint: `${jh.host}:${jh.port}`,
  })),
])

function hostNameById(id: number | null): string {
  if (id === null) return ''
  return hosts.value.find((h) => h.id === id)?.name ?? `#${id}`
}

const statusLabel = computed(() => {
  if (connState.value === 'connected') return `已连接 · ${connTarget.value}`
  if (connState.value === 'connecting') return '连接中…'
  return '未连接'
})

async function loadHosts(silent = false): Promise<void> {
  if (!silent && hosts.value.length === 0) {
    loadingHosts.value = true
  }
  try {
    hosts.value = await fetchSshHosts()
    hostError.value = ''
  } catch (err) {
    hostError.value = err instanceof Error ? err.message : '加载主机列表失败'
  } finally {
    loadingHosts.value = false
  }
}

async function confirmDiscardFormIfNeeded(): Promise<boolean> {
  if (!formDirty.value) return true
  return dialog.confirm({
    title: '放弃未保存的主机配置？',
    message: '当前表单有未保存的修改，切换后将丢失。',
    confirmText: '继续切换',
    cancelText: '留在此处',
  })
}

function applyHostToForm(item: SshHost): void {
  hydratingForm = true
  try {
    selectedHostId.value = item.id
    form.name = item.name
    form.host = item.host
    form.port = item.port
    form.username = item.username
    form.auth_type = item.auth_type
    form.secret = ''
    form.passphrase = ''
    form.jump_host_id = item.jump_host_id
    connError.value = null
    formDirty.value = false
  } finally {
    hydratingForm = false
  }
}

async function selectHost(item: SshHost): Promise<void> {
  if (selectedHostId.value === item.id && !formDirty.value) return
  if (!(await confirmDiscardFormIfNeeded())) return
  applyHostToForm(item)
}

function clearFormFields(): void {
  hydratingForm = true
  try {
    selectedHostId.value = null
    form.name = ''
    form.host = ''
    form.port = 22
    form.username = 'root'
    form.auth_type = 'password'
    form.secret = ''
    form.passphrase = ''
    form.jump_host_id = null
    connError.value = null
    formDirty.value = false
  } finally {
    hydratingForm = false
  }
}

async function resetForm(): Promise<void> {
  if (!(await confirmDiscardFormIfNeeded())) return
  clearFormFields()
}

async function saveBookmark(): Promise<void> {
  if (savingHost.value) return
  if (!Number.isInteger(form.port) || form.port < 1 || form.port > 65535) {
    toast.error('端口应为 1 至 65535 的整数')
    return
  }
  const host = form.host.trim()
  const username = form.username.trim()
  const name = form.name.trim() || `${username || 'root'}@${host}`
  if (!host || !username) {
    toast.error('请先填写主机地址和用户名')
    return
  }

  savingHost.value = true
  try {
    if (selectedHostId.value !== null) {
      const updated = await updateSshHost(selectedHostId.value, {
        name,
        host,
        port: Number(form.port) || 22,
        username,
        auth_type: form.auth_type,
        // 未输入新凭据时传 undefined 以保留库内已加密凭据
        secret: form.secret ? form.secret : undefined,
        passphrase:
          form.auth_type === 'key' && form.passphrase ? form.passphrase : undefined,
        jump_host_id: form.jump_host_id,
      })
      await loadHosts(true)
      applyHostToForm(updated)
      toast.success('已更新主机书签')
    } else {
      const created = await createSshHost({
        name,
        host,
        port: Number(form.port) || 22,
        username,
        auth_type: form.auth_type,
        secret: form.secret || null,
        passphrase: form.auth_type === 'key' ? form.passphrase || null : null,
        jump_host_id: form.jump_host_id,
      })
      await loadHosts(true)
      applyHostToForm(created)
      toast.success('已保存为常用主机')
    }
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '保存失败')
  } finally {
    savingHost.value = false
  }
}

async function removeBookmark(item: SshHost): Promise<void> {
  if (deletingHostId.value !== null) return
  const confirmed = await dialog.confirm({
    title: `删除主机「${item.name}」？`,
    message: '仅删除后台保存的连接配置，不影响远程服务器。',
    tone: 'danger',
    confirmText: '删除',
  })
  if (!confirmed) return
  deletingHostId.value = item.id
  try {
    await deleteSshHost(item.id)
    if (selectedHostId.value === item.id) clearFormFields()
    await loadHosts(true)
    toast.success('已删除主机')
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '删除失败')
  } finally {
    deletingHostId.value = null
  }
}

async function resetFingerprint(): Promise<void> {
  const target = selectedHost.value
  if (!target?.host_key_fingerprint || resettingFingerprint.value) return
  const confirmed = await dialog.confirm({
    title: `重置「${target.name}」的主机指纹？`,
    message: '仅在目标服务器重装系统或更换 SSH 主机密钥后操作，下次连接将重新记录指纹。',
    tone: 'danger',
    confirmText: '重置指纹',
  })
  if (!confirmed) return
  resettingFingerprint.value = true
  try {
    const updated = await clearSshFingerprint(target.id)
    await loadHosts(true)
    applyHostToForm(updated)
    toast.success('已清除主机指纹')
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '重置失败')
  } finally {
    resettingFingerprint.value = false
  }
}

function sendWs(payload: Record<string, unknown>): void {
  if (ws && ws.readyState === WebSocket.OPEN) {
    ws.send(JSON.stringify(payload))
  }
}

function syncTerminalSize(): void {
  if (!term || !fitAddon) return
  try {
    fitAddon.fit()
  } catch {
    return
  }
  if (connState.value === 'connected') {
    sendWs({ type: 'resize', cols: term.cols, rows: term.rows })
  }
}

function initTerminal(): void {
  if (term || !termMountRef.value) return
  term = new Terminal({
    cursorBlink: true,
    fontFamily:
      'ui-monospace, "JetBrains Mono", "SFMono-Regular", Menlo, Monaco, Consolas, monospace',
    fontSize: fontSize.value,
    lineHeight: 1.35,
    scrollback: 5000,
    theme: activePreset.value.theme,
  })
  fitAddon = new FitAddon()
  term.loadAddon(fitAddon)
  term.open(termMountRef.value)
  fitAddon.fit()
  term.writeln('\x1b[1;38;2;23;147;209m       /\\\x1b[0m')
  term.writeln('\x1b[1;38;2;23;147;209m      /  \\\x1b[0m      \x1b[1;36mqingci-webssh\x1b[0m \x1b[90m(Rust + russh + Binary WS)\x1b[0m')
  term.writeln('\x1b[1;38;2;23;147;209m     /\\   \\\x1b[0m     \x1b[90m提示符风格：\x1b[0m\x1b[90m[\x1b[1;31mroot\x1b[0m@\x1b[1;38;2;23;147;209mhost\x1b[0m \x1b[1;36m~/dir\x1b[90m]\x1b[1;31m#\x1b[0m')
  term.writeln('\x1b[1;38;2;23;147;209m    /  __  \\\x1b[0m    \x1b[90m请在上方填写主机信息或从左侧选择常用主机后点击「连接终端」。\x1b[0m')
  term.writeln('\x1b[1;38;2;23;147;209m   /  (  )  \\\x1b[0m')
  term.writeln('\x1b[1;38;2;23;147;209m  / __|  |__ \\\\\x1b[0m')
  term.writeln('')

  term.onData((data) => {
    if (connState.value === 'connected' && ws && ws.readyState === WebSocket.OPEN) {
      ws.send(utf8Encoder.encode(data))
    }
  })

  term.attachCustomKeyEventHandler((event) => {
    if (event.type !== 'keydown') return true
    if (event.ctrlKey && event.shiftKey && event.key.toLowerCase() === 'c') {
      const sel = term?.getSelection()
      if (sel) {
        void navigator.clipboard.writeText(sel).catch(() => {})
      }
      return false
    }
    if (event.ctrlKey && event.shiftKey && event.key.toLowerCase() === 'v') {
      event.preventDefault()
      void pasteToTerminal()
      return false
    }
    return true
  })

  resizeObserver = new ResizeObserver(() => {
    syncTerminalSize()
  })
  resizeObserver.observe(termMountRef.value)
}

function cleanupSocket(): void {
  attempt++
  if (pasteSocket) finishPaste()
  window.clearTimeout(connectTimer)
  window.clearInterval(sessionTimer)
  elapsed.value = 0
  if (pingTimer !== undefined) {
    window.clearInterval(pingTimer)
    pingTimer = undefined
  }
  if (colorTimer !== undefined) {
    window.clearTimeout(colorTimer)
    colorTimer = undefined
  }
  colorInjected = false
  if (ws) {
    const socket = ws
    ws = null
    socket.onopen = null
    socket.onmessage = null
    socket.onerror = null
    socket.onclose = null
    if (socket.readyState === WebSocket.OPEN || socket.readyState === WebSocket.CONNECTING) {
      socket.close(1000)
    }
  }
}

function disconnect(notice = '已主动断开连接'): void {
  cleanupSocket()
  if (connState.value !== 'idle') {
    connState.value = 'idle'
    connTarget.value = ''
    connFingerprint.value = ''
    term?.writeln(`\r\n\x1b[33m[${notice}]\x1b[0m`)
  }
}

async function connect(): Promise<void> {
  const host = form.host.trim()
  const username = form.username.trim()
  if (connState.value === 'connecting') return
  const port = form.port
  if (!Number.isInteger(port) || port < 1 || port > 65535) {
    connError.value = '端口应为 1 至 65535 的整数'
    return
  }
  if (!host || !username) {
    connError.value = '请填写主机地址和用户名'
    return
  }

  if (connState.value === 'connected') {
    const confirmed = await dialog.confirm({
      title: '断开当前终端并重新连接？',
      message: `当前正在连接 ${connTarget.value}，重连会终止正在执行的命令。`,
      confirmText: '重新连接',
      cancelText: '保持当前连接',
    })
    if (!confirmed) return
  }

  connError.value = null
  disconnect('重新建立连接')
  initTerminal()
  syncTerminalSize()

  const currentAttempt = attempt
  connState.value = 'connecting'
  connectTimer = window.setTimeout(() => {
    if (attempt !== currentAttempt || connState.value !== 'connecting') return
    connError.value = '连接超时，请检查网络和主机状态后重试'
    disconnect('连接超时')
  }, 30000)
  connTarget.value = `${username}@${host}:${port}`
  connFingerprint.value = ''
  term?.reset()
  term?.writeln(`\x1b[90m正在向网关申请一次性加密票据并连接 ${connTarget.value} …\x1b[0m`)

  let socket: WebSocket
  let ticket: string
  try {
    const ticketRes = await issueSshTicket({
      host_id: selectedHostId.value,
      jump_host_id: form.jump_host_id,
      host,
      port,
      username,
      auth_type: form.auth_type,
      password: form.auth_type === 'password' && form.secret ? form.secret : undefined,
      private_key: form.auth_type === 'key' && form.secret ? form.secret : undefined,
      passphrase: form.auth_type === 'key' && form.passphrase ? form.passphrase : undefined,
      cols: term?.cols ?? 100,
      rows: term?.rows ?? 30,
    })
    if (currentAttempt !== attempt) return
    ticket = ticketRes.ticket
    socket = new WebSocket(shellWsUrl(ticketRes.ws_path))
  } catch (err) {
    if (currentAttempt !== attempt) return
    cleanupSocket()
    connState.value = 'idle'
    connTarget.value = ''
    const msg = err instanceof Error ? err.message : '申请连接票据失败'
    connError.value = msg
    term?.writeln(`\r\n\x1b[31m[错误] ${msg}\x1b[0m`)
    return
  }

  socket.binaryType = 'arraybuffer'
  ws = socket

  socket.onopen = () => {
    socket.send(JSON.stringify({ type: 'auth', ticket }))
    pingTimer = window.setInterval(() => {
      sendWs({ type: 'ping' })
    }, 25_000)
  }

  socket.onmessage = (event) => {
    if (event.data instanceof ArrayBuffer) {
      term?.write(new Uint8Array(event.data))
      // 收到远端首包输出后延迟 350ms 注入 Arch 提示符与系统横幅，确保 MOTD 输出完毕
      if (autoColorShell.value && !colorInjected && connState.value === 'connected') {
        colorInjected = true
        colorTimer = window.setTimeout(() => {
          if (ws === socket && socket.readyState === WebSocket.OPEN) {
            socket.send(utf8Encoder.encode(SHELL_COLOR_INIT_CMD))
          }
        }, 350)
      }
      return
    }
    let msg: Record<string, unknown>
    try {
      msg = JSON.parse(String(event.data)) as Record<string, unknown>
    } catch {
      return
    }
    const type = msg.type
    if (type === 'ready' && connState.value === 'connecting') {
      window.clearTimeout(connectTimer)
      const started = Date.now()
      sessionTimer = window.setInterval(() => {
        elapsed.value = Math.floor((Date.now() - started) / 1000)
      }, 1000)
      connState.value = 'connected'
      if (typeof msg.target === 'string') connTarget.value = msg.target
      if (typeof msg.fingerprint === 'string') connFingerprint.value = msg.fingerprint
      term?.clear()
      term?.focus()
      syncTerminalSize()
      // TOFU：已保存书签首次连接成功后自动固定主机公钥指纹
      if (
        msg.is_new_fingerprint === true &&
        typeof msg.host_id === 'number' &&
        typeof msg.fingerprint === 'string' &&
        msg.fingerprint
      ) {
        void pinSshFingerprint(msg.host_id, msg.fingerprint)
          .then(() => loadHosts(true))
          .catch(() => {})
      }
    } else if (type === 'error' && typeof msg.message === 'string') {
      connError.value = msg.message
      term?.writeln(`\r\n\x1b[31m[错误] ${msg.message}\x1b[0m`)
    } else if (type === 'closed') {
      cleanupSocket()
      const reason = typeof msg.reason === 'string' ? msg.reason : '连接已关闭'
      term?.writeln(`\r\n\x1b[33m[${reason}]\x1b[0m`)
      connState.value = 'idle'
      connTarget.value = ''
      connFingerprint.value = ''
    }
  }

  socket.onerror = () => {
    connError.value = 'WebSocket 网关连接失败，请确认 Rust WebSSH 服务已启动'
  }

  socket.onclose = (event) => {
    if (ws !== socket) return
    cleanupSocket()
    if (connState.value !== 'idle') {
      connState.value = 'idle'
      connTarget.value = ''
      connFingerprint.value = ''
      if (event.code === 4429) {
        connError.value = '并发 SSH 会话已达上限，请先关闭其他终端'
      } else if (event.code !== 1000 && !connError.value) {
        connError.value = '连接异常断开（' + event.code + '），可检查网络后手动重连'
        term?.writeln(`\r\n\x1b[33m[连接已断开 (code ${event.code})]\x1b[0m`)
      }
    }
  }
}

function clearScreen(): void {
  term?.clear()
  term?.focus()
}

async function toggleFullscreen(): Promise<void> {
  const el = termStageRef.value
  if (!el) return
  try {
    if (document.fullscreenElement === el) {
      await document.exitFullscreen()
    } else {
      await el.requestFullscreen()
    }
  } catch {
    isFullscreen.value = !isFullscreen.value
  }
  await nextTick()
  syncTerminalSize()
}

function onFullscreenChange(): void {
  isFullscreen.value = document.fullscreenElement === termStageRef.value
  window.setTimeout(syncTerminalSize, 60)
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape' && isFullscreen.value && !document.fullscreenElement) {
    isFullscreen.value = false
    void nextTick(() => syncTerminalSize())
  }
}

function beforeUnload(event: BeforeUnloadEvent): void {
  if (connState.value === 'idle' && !formDirty.value) return
  event.preventDefault()
  event.returnValue = ''
}

watch(
  form,
  () => {
    if (!hydratingForm) formDirty.value = true
  },
  { flush: 'sync' },
)

onMounted(async () => {
  setPageMeta({ title: '远程终端' })
  initTerminal()
  document.addEventListener('fullscreenchange', onFullscreenChange)
  document.addEventListener('click', onDocClick)
  window.addEventListener('keydown', onKeydown)
  window.addEventListener('beforeunload', beforeUnload)
  await loadHosts()
})

onUnmounted(() => {
  document.removeEventListener('fullscreenchange', onFullscreenChange)
  document.removeEventListener('click', onDocClick)
  window.removeEventListener('keydown', onKeydown)
  window.removeEventListener('beforeunload', beforeUnload)
  cleanupSocket()
  resizeObserver?.disconnect()
  resizeObserver = null
  term?.dispose()
  term = null
  fitAddon = null
})

onBeforeRouteLeave(async () => {
  if (connState.value !== 'idle') {
    const leave = await dialog.confirm({
      title: '当前 SSH 会话仍在运行',
      message: formDirty.value ? '离开会断开终端并丢弃未保存的主机配置，确定离开吗？' : '离开页面将断开终端连接，确定离开吗？',
      tone: 'danger',
      confirmText: '断开并离开',
      cancelText: '留在此页',
    })
    if (!leave) return false
    return true
  }
  if (formDirty.value) {
    return dialog.confirm({
      title: '放弃未保存的主机配置？',
      message: '表单中的修改尚未保存，离开后将丢失。',
      confirmText: '离开',
      cancelText: '留在此页',
    })
  }
  return true
})
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <div class="head">
      <h1 class="title">远程终端</h1>
      <div class="head__status" :class="`is-${connState}`">
        <span class="head__dot" aria-hidden="true" />
        <span>{{ statusLabel }}</span>
      </div>
    </div>

    <div class="workspace">
      <!-- 左侧：常用主机书签 -->
      <aside :inert="savingHost" class="hosts" aria-label="常用主机">
        <div class="hosts__head">
          <h2 class="hosts__title">常用主机</h2>
          <button class="link" type="button" @click="resetForm">＋ 新建</button>
        </div>

        <input v-if="hosts.length" class="field__input host-filter" type="search" v-model="hostSearch"
          aria-label="搜索主机" placeholder="备注、地址、用户名或端口" />
        <p v-if="hostError" class="hosts__empty" role="alert">{{ hostError }}
          <button type="button" class="link" @click="loadHosts()">重试</button>
        </p>
        <p v-if="loadingHosts" class="hosts__empty">加载中…</p>
        <p v-else-if="!hosts.length && !hostError" class="hosts__empty">
          还没有保存的主机，可在右侧填写后保存为常用主机。
        </p>

        <p v-else-if="hostSearch && !visibleHosts.length" class="hosts__empty">没有匹配的主机
          <button class="link" type="button" @click="hostSearch = ''">清除搜索</button>
        </p>
        <ul v-else class="hosts__list">
          <li
            v-for="item in visibleHosts"
            :key="item.id"
            class="host-card"
            :class="{ 'is-active': selectedHostId === item.id }"
          >
            <button class="host-card__select" type="button" @click="selectHost(item)">
              <span class="host-card__name">{{ item.name }}</span>
              <span class="host-card__addr mono">
                {{ item.username }}@{{ item.host }}:{{ item.port }}
              </span>
              <span class="host-card__tag">
                {{ item.auth_type === 'key' ? '私钥' : '密码' }}
                {{ item.has_secret ? '· 已存凭据' : '· 每次输入' }}
                {{ item.host_key_fingerprint ? '· 已锁指纹' : '' }}
                {{ item.jump_host_id ? `· 经由 ${hostNameById(item.jump_host_id)}` : '' }}
              </span>
            </button>
            <button
              class="host-card__del link link--danger"
              type="button"
              :disabled="deletingHostId === item.id"
              @click="removeBookmark(item)"
            >
              {{ deletingHostId === item.id ? '…' : '删' }}
            </button>
          </li>
        </ul>
      </aside>

      <!-- 右侧：连接表单 + 终端画布 -->
      <div class="main">
        <form :inert="savingHost" class="connect-card" @submit.prevent="connect">
          <div class="connect-grid">
            <label class="field">
              <span class="field__label">备注名（保存书签用）</span>
              <input
                v-model="form.name"
                class="field__input"
                type="text"
                placeholder="例如：腾讯云主站"
              />
            </label>
            <label class="field field--host">
              <span class="field__label">主机地址 *</span>
              <input
                v-model="form.host"
                class="field__input mono"
                type="text"
                required
                placeholder="IP 或域名，如 1.2.3.4"
              />
            </label>
            <label class="field field--port">
              <span class="field__label">端口</span>
              <input
                v-model.number="form.port"
                class="field__input mono"
                type="number"
                min="1"
                max="65535"
              />
            </label>
            <label class="field">
              <span class="field__label">用户名 *</span>
              <input
                v-model="form.username"
                class="field__input mono"
                type="text"
                required
                placeholder="root"
              />
            </label>
            <div class="field">
              <span class="field__label">认证方式</span>
              <SelectField
                :model-value="form.auth_type"
                :options="authOptions"
                @update:model-value="form.auth_type = ($event === 'key' ? 'key' : 'password')"
              />
            </div>
            <div class="field">
              <span class="field__label">SSH 跳板机（ProxyJump）</span>
              <SelectField
                :model-value="form.jump_host_id"
                :options="jumpOptions"
                @update:model-value="form.jump_host_id = typeof $event === 'number' ? $event : null"
              />
            </div>
          </div>

          <div v-if="form.auth_type === 'password'" class="connect-secret">
            <label class="field">
              <span class="field__label">
                登录密码
                <em v-if="selectedHost?.has_secret && selectedHost.auth_type === 'password'">
                  （已加密保存，留空直接使用）
                </em>
              </span>
              <input
                v-model="form.secret"
                class="field__input"
                type="password"
                autocomplete="off"
                :placeholder="
                  selectedHost?.has_secret && selectedHost.auth_type === 'password'
                    ? '留空使用已保存密码，或输入新密码覆盖'
                    : '输入 SSH 密码'
                "
              />
            </label>
          </div>

          <div v-else class="connect-secret connect-secret--key">
            <label class="field">
              <span class="field__label">
                SSH 私钥（PEM / OpenSSH）
                <em v-if="selectedHost?.has_secret && selectedHost.auth_type === 'key'">
                  （已加密保存，留空直接使用）
                </em>
              </span>
              <textarea
                v-model="form.secret"
                class="field__input mono"
                rows="3"
                placeholder="-----BEGIN OPENSSH PRIVATE KEY-----"
              />
            </label>
            <label class="field">
              <span class="field__label">私钥口令（无口令可留空）</span>
              <input
                v-model="form.passphrase"
                class="field__input"
                type="password"
                autocomplete="off"
                placeholder="可选"
              />
            </label>
          </div>

          <p v-if="connError" class="hint hint--error">{{ connError }}</p>

          <div class="connect-actions">
            <button
              class="button button--primary"
              type="submit"
              :disabled="connState === 'connecting'"
            >
              {{ connState === 'connecting' ? '连接中…' : connState === 'connected' ? '重新连接' : '连接终端' }}
            </button>
            <button
              v-if="connState !== 'idle'"
              class="button button--ghost"
              type="button"
              @click="disconnect()"
            >
              {{ connState === 'connecting' ? '取消连接' : '断开' }}
            </button>
            <button
              class="button button--ghost"
              type="button"
              :disabled="savingHost"
              @click="saveBookmark"
            >
              {{ savingHost ? '保存中…' : selectedHostId !== null ? '更新书签' : '保存为常用主机' }}
            </button>
            <button
              v-if="selectedHost?.host_key_fingerprint"
              class="link link--danger"
              type="button"
              :disabled="resettingFingerprint"
              @click="resetFingerprint"
            >
              {{ resettingFingerprint ? '重置中…' : '重置指纹' }}
            </button>
          </div>
        </form>

        <!-- 连接本地局域网虚拟机指引 -->
        <details class="lan-guide">
          <summary class="lan-guide__summary">
            想连接本地局域网里的虚拟机（192.168.x.x）？
          </summary>
          <div class="lan-guide__body">
            <p>
              云服务器无法直接访问家庭/局域网私网 IP，任选以下一种方式打通即可直接在此终端连接：
            </p>
            <ul>
              <li>
                <strong>推荐 · Tailscale / WireGuard 组网</strong>：在云服务器与本地虚拟机（或宿主机开子网路由）都安装 Tailscale，直接在本页填写分配的
                <code>100.x.x.x</code> 地址即可直连。
              </li>
              <li>
                <strong>零额外软件 · SSH 反向隧道</strong>：在本地虚拟机执行以下命令将本地 22 端口映射到云服务器（需云服务器 sshd 开启 <code>GatewayPorts yes</code>），然后在本页连接 <code>云服务器IP:2222</code>：
                <div class="lan-guide__cmd">
                  <code class="mono">ssh -N -f -R 0.0.0.0:2222:127.0.0.1:22 root@你的云服务器IP</code>
                  <button class="link" type="button" @click="copyTunnelCmd">复制</button>
                </div>
              </li>
            </ul>
          </div>
        </details>

        <!-- 终端舞台 -->
        <section
          ref="termStageRef"
          class="terminal-stage"
          :class="{ 'is-fullscreen': isFullscreen }"
          :style="{ background: activePreset.stageBg }"
          aria-label="SSH 终端窗口"
        >
          <div
            class="terminal-bar"
            :style="{ background: activePreset.barBg, color: activePreset.barFg }"
          >
            <span class="terminal-bar__title mono">
              {{ connTarget || '未连接' }}
              <template v-if="connFingerprint"> · {{ connFingerprint }}</template>
            </span>
            <div class="terminal-bar__actions">
              <span class="mono" v-if="connState === 'connected'" title="本次连接时长">{{ sessionDuration }}</span>
              <div ref="themeMenuRef" class="theme-dropdown">
                <button
                  class="theme-trigger"
                  type="button"
                  :aria-expanded="themeMenuOpen"
                  aria-haspopup="listbox"
                  @click.stop="themeMenuOpen = !themeMenuOpen"
                >
                  <span
                    class="theme-chip__dot"
                    :style="{ background: activePreset.swatch }"
                    aria-hidden="true"
                  />
                  <span>{{ activePreset.label }}</span>
                  <span class="theme-trigger__caret" aria-hidden="true">▾</span>
                </button>
                <ul v-if="themeMenuOpen" class="theme-menu" role="listbox" aria-label="终端配色方案">
                  <li v-for="preset in TERMINAL_THEMES" :key="preset.id" role="option" :aria-selected="activeThemeId === preset.id">
                    <button
                      class="theme-menu__item"
                      :class="{ 'is-active': activeThemeId === preset.id }"
                      type="button"
                      @click="selectTheme(preset.id)"
                    >
                      <span
                        class="theme-chip__dot"
                        :style="{ background: preset.swatch }"
                        aria-hidden="true"
                      />
                      <span class="theme-menu__label">{{ preset.label }}</span>
                      <span v-if="activeThemeId === preset.id" class="theme-menu__check" aria-hidden="true">✓</span>
                    </button>
                  </li>
                </ul>
              </div>
              <button
                class="theme-chip"
                :class="{ 'is-active': autoColorShell }"
                type="button"
                title="连接后自动为当前 Linux 会话开启 Arch 风格彩色提示符与 ls/grep 高亮（不修改远端 .bashrc）"
                @click="toggleAutoColorShell"
              >
                <span>{{ autoColorShell ? '✓ Arch 彩显' : 'Arch 彩显' }}</span>
              </button>
              <button
                v-if="connState === 'connected'"
                class="link"
                type="button"
                title="为当前会话（含 su / sudo 切换后）立即重新应用 Arch 彩色提示符与 ls/grep 高亮"
                @click="applyShellColors"
              >
                彩色命令
              </button>
              <span class="terminal-bar__sep" aria-hidden="true" />
              <button
                class="link"
                type="button"
                title="缩小字号"
                :disabled="fontSize <= 12"
                @click="adjustFontSize(-1)"
              >
                A-
              </button>
              <button
                class="link"
                type="button"
                title="放大字号"
                :disabled="fontSize >= 20"
                @click="adjustFontSize(1)"
              >
                A+
              </button>
              <button
                v-if="connState === 'connected'"
                class="link"
                type="button"
                title="从剪贴板粘贴文本到远程终端（快捷键 Ctrl+Shift+V）"
                @click="pasteToTerminal"
              >
                粘贴
              </button>
              <button
                v-if="connState === 'connected'"
                class="link"
                type="button"
                @click="disconnect()"
              >
                断开
              </button>
              <button
                v-else-if="connState === 'idle' && form.host.trim() && form.username.trim()"
                class="link"
                type="button"
                @click="connect"
              >
                重连
              </button>
              <button class="link" type="button" @click="clearScreen">清屏</button>
              <button class="link" type="button" @click="toggleFullscreen">
                {{ isFullscreen ? '退出全屏' : '全屏' }}
              </button>
            </div>
          </div>
          <div ref="termMountRef" class="terminal-mount" @paste.capture="onPaste" />
          <dialog ref="pasteDialog" class="paste-confirm" @cancel.prevent="finishPaste()" aria-labelledby="paste-heading">
            <h3 id="paste-heading">粘贴到 {{ connTarget }}？</h3>
            <p>共 {{ pendingLines }} 行，{{ pasteText.length }} 个字符。换行可能立即执行命令，请核对内容。</p>
            <pre>{{ pasteText }}</pre>
            <button autofocus type="button" class="button button--sm" @click="finishPaste()">取消</button>
            <button type="button" class="button button--sm button--primary" @click="finishPaste(true)">确认粘贴</button>
          </dialog>
        </section>
      </div>
    </div>
  </ContentPage>
</template>

<style scoped>
.host-filter { margin-block: .5rem; width: 100%; }
.paste-confirm {
  margin: auto; width: min(32rem, 92vw); padding: 1.2rem; overflow-wrap: anywhere;
  border: 1px solid var(--color-border); border-radius: var(--radius-lg);
  background: var(--color-surface-elevated); color: var(--color-text);
}
.paste-confirm::backdrop { background: rgb(0 0 0 / .55); }
.paste-confirm pre { max-height: 38dvh; overflow: auto; padding: .75rem; white-space: pre-wrap; background: var(--color-input); }
.paste-confirm p, .paste-confirm pre { margin-block: .8rem; font-size: .875rem; }
.paste-confirm button + button { margin-left: .6rem; }

.head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  margin-bottom: 1.25rem;
}

.head__status {
  display: inline-flex;
  align-items: center;
  gap: 0.45rem;
  padding: 0.25rem 0.7rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-pill);
  background: var(--color-surface);
  font-size: var(--text-xs);
  color: var(--color-text-muted);
}

.head__dot {
  width: 0.5rem;
  height: 0.5rem;
  border-radius: 50%;
  background: var(--color-text-dim);
}

.head__status.is-connecting .head__dot {
  background: var(--color-warn);
}

.head__status.is-connected {
  border-color: rgba(34, 197, 94, 0.35);
  color: var(--color-text);
}

.head__status.is-connected .head__dot {
  background: #22c55e;
}

.workspace {
  display: grid;
  grid-template-columns: 15.5rem minmax(0, 1fr);
  gap: var(--space-5);
  align-items: start;
}

.hosts {
  padding: var(--space-4);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  background: var(--color-surface);
  box-shadow: var(--shadow-card);
}

.hosts__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 0.75rem;
}

.hosts__title {
  margin: 0;
  font-size: var(--text-sm);
  font-weight: 600;
}

.hosts__empty {
  margin: 0;
  font-size: var(--text-xs);
  line-height: 1.6;
  color: var(--color-text-dim);
}

.hosts__list {
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
  margin: 0;
  padding: 0;
  list-style: none;
}

.host-card {
  display: flex;
  align-items: flex-start;
  gap: 0.35rem;
  padding: 0.55rem 0.65rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-sm);
  background: var(--color-input);
  transition:
    border-color 0.16s var(--ease-out),
    background-color 0.16s var(--ease-out);
}

.host-card:hover {
  border-color: var(--color-border-strong);
}

.host-card.is-active {
  border-color: var(--color-accent-border);
  background: var(--color-accent-soft);
}

.host-card__select {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
  padding: 0;
  border: 0;
  background: transparent;
  color: inherit;
  text-align: left;
  cursor: pointer;
}

.host-card__name {
  font-size: var(--text-sm);
  font-weight: 600;
  color: var(--color-text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.host-card__addr {
  font-size: 0.72rem;
  color: var(--color-text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.host-card__tag {
  font-size: 0.7rem;
  color: var(--color-text-dim);
}

.host-card__del {
  flex-shrink: 0;
  font-size: var(--text-xs);
}

.main {
  display: flex;
  flex-direction: column;
  gap: var(--space-4);
  min-width: 0;
}

.connect-card {
  padding: var(--space-4) var(--space-5);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  background: var(--color-surface);
  box-shadow: var(--shadow-card);
}

.connect-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(10.5rem, 1fr));
  gap: 0.75rem;
}

.field {
  display: flex;
  flex-direction: column;
  gap: 0.3rem;
}

.field__label {
  font-size: var(--text-xs);
  color: var(--color-text-muted);
}

.field__label em {
  font-style: normal;
  color: var(--color-accent);
}

.field__input {
  width: 100%;
  padding: 0.45rem 0.65rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-input);
  color: var(--color-text);
  font-size: var(--text-sm);
}

.field__input:focus {
  outline: none;
  border-color: var(--color-accent-border);
}

.connect-secret {
  margin-top: 0.75rem;
}

.connect-secret--key {
  display: grid;
  grid-template-columns: 1fr;
  gap: 0.65rem;
}

.connect-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  margin-top: 0.85rem;
}

.terminal-stage {
  display: flex;
  flex-direction: column;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  background: #09090b;
  box-shadow: var(--shadow-card);
}

.terminal-stage.is-fullscreen {
  position: fixed;
  inset: 0;
  z-index: var(--z-modal, 80);
  border-radius: 0;
  border: 0;
}

.terminal-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem 0.75rem;
  padding: 0.45rem 0.85rem;
  border-bottom: 1px solid var(--color-border-soft);
  border-radius: var(--radius-lg) var(--radius-lg) 0 0;
  font-size: var(--text-xs);
}

.terminal-bar__actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.35rem;
}

.terminal-bar__sep {
  width: 1px;
  height: 0.9rem;
  margin: 0 0.25rem;
  background: var(--color-border);
}

.theme-dropdown {
  position: relative;
}

.theme-trigger {
  display: inline-flex;
  align-items: center;
  gap: 0.38rem;
  padding: 0.22rem 0.58rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-xs);
  background: rgba(255, 255, 255, 0.05);
  color: inherit;
  font-size: 0.75rem;
  cursor: pointer;
  transition:
    border-color 0.16s var(--ease-out),
    background-color 0.16s var(--ease-out);
}

.theme-trigger:hover {
  border-color: var(--color-border-strong);
  background: rgba(255, 255, 255, 0.09);
}

.theme-trigger__caret {
  font-size: 0.65rem;
  opacity: 0.7;
}

.theme-menu {
  position: absolute;
  top: calc(100% + 0.35rem);
  right: 0;
  z-index: var(--z-popover, 50);
  min-width: 9.5rem;
  margin: 0;
  padding: 0.3rem;
  list-style: none;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-md);
  background: var(--color-surface);
  box-shadow: var(--shadow-popover);
}

.theme-menu__item {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  width: 100%;
  padding: 0.4rem 0.6rem;
  border: 0;
  border-radius: var(--radius-xs);
  background: transparent;
  color: var(--color-text-muted);
  font-size: var(--text-xs);
  text-align: left;
  cursor: pointer;
  transition:
    color 0.14s var(--ease-out),
    background-color 0.14s var(--ease-out);
}

.theme-menu__item:hover {
  color: var(--color-text);
  background: var(--color-hover);
}

.theme-menu__item.is-active {
  color: var(--color-accent);
  background: var(--color-accent-soft);
  font-weight: 600;
}

.theme-menu__label {
  flex: 1;
}

.theme-menu__check {
  font-size: 0.7rem;
}

.theme-chip {
  display: inline-flex;
  align-items: center;
  gap: 0.3rem;
  padding: 0.18rem 0.48rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-pill);
  background: rgba(255, 255, 255, 0.04);
  color: inherit;
  font-size: 0.72rem;
  cursor: pointer;
  transition:
    border-color 0.16s var(--ease-out),
    background-color 0.16s var(--ease-out);
}

.theme-chip:hover {
  border-color: var(--color-border-strong);
}

.theme-chip.is-active {
  border-color: var(--color-accent);
  background: var(--color-accent-soft);
  color: var(--color-accent);
  font-weight: 600;
}

.theme-chip__dot {
  width: 0.52rem;
  height: 0.52rem;
  border-radius: 50%;
  box-shadow: inset 0 0 0 1px rgba(0, 0, 0, 0.25);
}

.lan-guide {
  padding: 0.65rem 0.95rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-md);
  background: var(--color-surface);
  font-size: var(--text-xs);
  color: var(--color-text-muted);
}

.lan-guide__summary {
  cursor: pointer;
  font-weight: 500;
  color: var(--color-text);
  user-select: none;
}

.lan-guide__body {
  margin-top: 0.6rem;
  line-height: 1.7;
}

.lan-guide__body p {
  margin: 0 0 0.4rem;
}

.lan-guide__body ul {
  margin: 0;
  padding-left: 1.15rem;
}

.lan-guide__body li + li {
  margin-top: 0.45rem;
}

.lan-guide__cmd {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  margin-top: 0.35rem;
  padding: 0.4rem 0.65rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-xs);
  background: var(--color-input);
  color: var(--color-text);
}

.terminal-mount {
  height: 30rem;
  padding: 0.5rem 0.65rem;
  overflow: hidden;
}

.terminal-stage.is-fullscreen .terminal-mount {
  flex: 1;
  height: auto;
}

@media (max-width: 60rem) {
  .workspace {
    grid-template-columns: 1fr;
  }
}
</style>
