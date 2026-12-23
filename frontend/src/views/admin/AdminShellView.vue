<script setup lang="ts">
/**
 * 后台远程终端（WebSSH）。
 *
 * - 多标签页并发 SSH 会话（最多 5 个独立标签，保留各自的 Terminal / WebSocket / SFTP 上下文）；
 * - 沉浸式工作区：可折叠左侧主机书签栏与顶部连接配置（连上后自动折叠，书签支持一键直连）；
 * - 运维增强：WebGL 加速（失败自动降级）、Ctrl+Shift+F 终端内搜索、可点击链接、
 *   自定义快捷命令抽屉、实时 RTT 延迟、选即复制/右键粘贴、日志导出、断线自动重连；
 * - 复用 Rust 网关同一 SSH 会话的 SFTP 文件管理器（含拖拽上传）。
 */
import '@xterm/xterm/css/xterm.css'

import { FitAddon } from '@xterm/addon-fit'
import { SearchAddon } from '@xterm/addon-search'
import { WebLinksAddon } from '@xterm/addon-web-links'
import { WebglAddon } from '@xterm/addon-webgl'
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
import ShellSftpPanel, {
  type SftpClientApi,
  type SftpEntry,
} from '../../components/shell/ShellSftpPanel.vue'
import ShellSnippetsDrawer from '../../components/shell/ShellSnippetsDrawer.vue'
import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
import { useToast } from '../../composables/useToast'

type ConnState = 'idle' | 'connecting' | 'connected'

interface ConnectSnapshot {
  host_id: number | null
  jump_host_id: number | null
  host: string
  port: number
  username: string
  auth_type: SshAuthType
  password?: string
  private_key?: string
  passphrase?: string
  label: string
}

interface PendingSftpReq {
  resolve: (value: any) => void
  reject: (err: Error) => void
  timer: number
  chunks?: Uint8Array[]
  name?: string
  totalSize?: number
  onProgress?: (loaded: number, total: number) => void
}

interface TabRuntime {
  mountEl: HTMLDivElement | null
  term: Terminal | null
  fitAddon: FitAddon | null
  searchAddon: SearchAddon | null
  webglAddon: WebglAddon | null
  resizeObserver: ResizeObserver | null
  resizeRaf: number | null
  ws: WebSocket | null
  pingTimer: number | undefined
  connectTimer: number | undefined
  sessionTimer: number | undefined
  colorTimer: number | undefined
  reconnectTimer: number | undefined
  colorInjected: boolean
  attempt: number
  userDisconnected: boolean
  sftpPending: Map<string, PendingSftpReq>
}

interface ShellTab {
  id: number
  label: string
  state: ConnState
  target: string
  fingerprint: string
  error: string | null
  elapsed: number
  rttMs: number | null
  reconnectCount: number
  lastConnect: ConnectSnapshot | null
  sftpApi: SftpClientApi | null
}

const tabRuntimes = new Map<number, TabRuntime>()

function getRuntime(tabId: number): TabRuntime | undefined {
  return tabRuntimes.get(tabId)
}

const MAX_TABS = 5
const MAX_RECONNECT = 3
const UPLOAD_CHUNK_BYTES = 192 * 1024

const dialog = useDialog()
const toast = useToast()
const utf8Encoder = new TextEncoder()

// ---------------- 主机书签与表单 ----------------
const hosts = ref<SshHost[]>([])
const hostSearch = ref('')
const activeHostGroup = ref('全部')
const hostError = ref('')
const loadingHosts = ref(true)
const savingHost = ref(false)
const deletingHostId = ref<number | null>(null)
const resettingFingerprint = ref(false)
const selectedHostId = ref<number | null>(null)
const formDirty = ref(false)
let hydratingForm = false

const hostGroups = computed<string[]>(() => {
  const set = new Set<string>()
  for (const h of hosts.value) {
    set.add((h.group_name || '默认').trim() || '默认')
  }
  return ['全部', ...Array.from(set).sort((a, b) => a.localeCompare(b, 'zh-CN'))]
})

const visibleHosts = computed(() => {
  const query = hostSearch.value.trim().toLowerCase()
  return hosts.value.filter((item) => {
    const grp = (item.group_name || '默认').trim() || '默认'
    if (activeHostGroup.value !== '全部' && grp !== activeHostGroup.value) return false
    if (!query) return true
    return [item.name, grp, `${item.username}@${item.host}:${item.port}`].some((value) =>
      value.toLowerCase().includes(query),
    )
  })
})

const form = reactive({
  name: '',
  group_name: '默认',
  host: '',
  port: 22,
  username: 'root',
  auth_type: 'password' as SshAuthType,
  secret: '',
  passphrase: '',
  jump_host_id: null as number | null,
})

const selectedHost = computed(
  () => hosts.value.find((h) => h.id === selectedHostId.value) ?? null,
)

const jumpCandidates = computed(() =>
  hosts.value.filter(
    (h) => h.id !== selectedHostId.value && h.jump_host_id === null && h.has_secret,
  ),
)

const authOptions: SelectOption[] = [
  { value: 'password', label: '密码认证', hint: '口令 / PAM' },
  { value: 'key', label: 'SSH 私钥', hint: 'PEM / OpenSSH' },
]

const jumpOptions = computed<SelectOption[]>(() => [
  { value: null, label: '直连（无跳板机）' },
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

// ---------------- 主题与偏好 ----------------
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

const THEME_KEY = 'qingci_shell_theme'
const FONT_SIZE_KEY = 'qingci_shell_font_size'
const AUTO_COLOR_KEY = 'qingci_shell_auto_color'
const SIDEBAR_KEY = 'qingci_shell_sidebar_open'
const WEBGL_KEY = 'qingci_shell_webgl'
const COPY_ON_SELECT_KEY = 'qingci_shell_copy_on_select'
const AUTO_RECONNECT_KEY = 'qingci_shell_auto_reconnect'
const DANGER_GUARD_KEY = 'qingci_shell_danger_guard'
const DANGER_CMD_RE =
  /rm\s+-[^\n]*r[^\n]*f\s+\/(\s|$|\*)|\bmkfs(\.[a-z0-9]+)?\b|\bdd\s+if=|\b(shutdown|reboot|poweroff|init\s+0)\b|:\(\)\s*\{/i

function readPref(key: string): string | null {
  try {
    return window.localStorage.getItem(key)
  } catch {
    return null
  }
}

function savePref(key: string, value: string): void {
  try {
    window.localStorage.setItem(key, value)
  } catch {
    // 忽略无痕模式或存储配额限制
  }
}

const savedThemeId = readPref(THEME_KEY)
const activeThemeId = ref(
  TERMINAL_THEMES.some((t) => t.id === savedThemeId) ? (savedThemeId as string) : 'arch',
)
const savedFontSize = Number(readPref(FONT_SIZE_KEY))
const fontSize = ref(
  Number.isFinite(savedFontSize) && savedFontSize >= 12 && savedFontSize <= 20 ? savedFontSize : 14,
)
const autoColorShell = ref(readPref(AUTO_COLOR_KEY) !== '0')
const sidebarOpen = ref(readPref(SIDEBAR_KEY) !== '0')
const configOpen = ref(true)
const webglEnabled = ref(readPref(WEBGL_KEY) !== '0')
const copyOnSelect = ref(readPref(COPY_ON_SELECT_KEY) === '1')
const autoReconnect = ref(readPref(AUTO_RECONNECT_KEY) !== '0')
const dangerGuard = ref(readPref(DANGER_GUARD_KEY) !== '0')
const broadcastMode = ref(false)
const sidePanel = ref<'none' | 'sftp' | 'snippets'>('none')
const themeMenuOpen = ref(false)
const themeMenuRef = ref<HTMLElement | null>(null)
const isFullscreen = ref(false)
const termStageRef = ref<HTMLDivElement | null>(null)

const activePreset = computed(
  () => TERMINAL_THEMES.find((t) => t.id === activeThemeId.value) ?? TERMINAL_THEMES[0]!,
)

// ---------------- 终端内搜索 ----------------
const searchOpen = ref(false)
const searchQuery = ref('')
const searchCase = ref(false)
const searchRegex = ref(false)
const searchInputRef = ref<HTMLInputElement | null>(null)

// ---------------- Arch 彩显脚本 ----------------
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

// ---------------- 多标签会话管理 ----------------
let nextTabSeq = 1
const tabs = reactive<ShellTab[]>([])
const activeTabId = ref<number | null>(null)
const connectedTabCount = computed(() => tabs.filter((t) => t.state === 'connected').length)
watch(connectedTabCount, (count) => {
  if (count < 2 && broadcastMode.value) broadcastMode.value = false
})

const activeTab = computed<ShellTab | null>(
  () => tabs.find((t) => t.id === activeTabId.value) ?? null,
)

const anyActiveSession = computed(() => tabs.some((t) => t.state !== 'idle'))

const statusLabel = computed(() => {
  const t = activeTab.value
  if (!t) return '未连接'
  if (t.state === 'connected') return `已连接 · ${t.target}`
  if (t.state === 'connecting') return '连接中…'
  return '未连接'
})

function formatDuration(seconds: number): string {
  return [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60, seconds % 60]
    .map((n) => String(n).padStart(2, '0'))
    .join(':')
}

function rttClass(ms: number | null): string {
  if (ms === null) return ''
  if (ms < 80) return 'rtt-ok'
  if (ms < 200) return 'rtt-warn'
  return 'rtt-bad'
}

function createTab(label = '新终端'): ShellTab {
  const id = nextTabSeq++
  const runtime: TabRuntime = {
    mountEl: null,
    term: null,
    fitAddon: null,
    searchAddon: null,
    webglAddon: null,
    resizeObserver: null,
    resizeRaf: null,
    ws: null,
    pingTimer: undefined,
    connectTimer: undefined,
    sessionTimer: undefined,
    colorTimer: undefined,
    reconnectTimer: undefined,
    colorInjected: false,
    attempt: 0,
    userDisconnected: false,
    sftpPending: new Map(),
  }
  tabRuntimes.set(id, runtime)
  const tab: ShellTab = {
    id,
    label,
    state: 'idle',
    target: '',
    fingerprint: '',
    error: null,
    elapsed: 0,
    rttMs: null,
    reconnectCount: 0,
    lastConnect: null,
    sftpApi: null,
  }
  tabs.push(tab)
  activeTabId.value = id
  return tab
}

function setTabMountRef(tab: ShellTab, el: unknown): void {
  const rt = getRuntime(tab.id)
  if (!rt) return
  const node = el instanceof HTMLDivElement ? el : null
  rt.mountEl = node
  if (node && !rt.term) {
    initTabTerminal(tab)
  }
}

function loadWebgl(tabId: number): void {
  const rt = getRuntime(tabId)
  if (!rt?.term || !webglEnabled.value || rt.webglAddon) return
  try {
    const addon = new WebglAddon()
    addon.onContextLoss(() => {
      try {
        addon.dispose()
      } catch {
        // 忽略已释放上下文
      }
      if (rt.webglAddon === addon) rt.webglAddon = null
    })
    rt.term.loadAddon(addon)
    rt.webglAddon = addon
  } catch {
    rt.webglAddon = null
  }
}

function unloadWebgl(tabId: number): void {
  const rt = getRuntime(tabId)
  if (!rt?.webglAddon) return
  const addon = rt.webglAddon
  rt.webglAddon = null
  try {
    addon.dispose()
  } catch {
    // 忽略已被 terminal 释放的 addon
  }
}

function syncTabSize(tab: ShellTab): void {
  const rt = getRuntime(tab.id)
  if (!rt?.term || !rt.fitAddon || !rt.mountEl || tab.id !== activeTabId.value) return
  if (rt.mountEl.offsetWidth === 0 || rt.mountEl.offsetHeight === 0) return
  try {
    rt.fitAddon.fit()
  } catch {
    return
  }
  if (tab.state === 'connected') {
    sendTabWs(tab.id, { type: 'resize', cols: rt.term.cols, rows: rt.term.rows })
  }
}

function initTabTerminal(tab: ShellTab): void {
  const rt = getRuntime(tab.id)
  if (!rt || rt.term || !rt.mountEl) return
  const term = new Terminal({
    cursorBlink: true,
    fontFamily:
      'ui-monospace, "JetBrains Mono", "SFMono-Regular", Menlo, Monaco, Consolas, monospace',
    fontSize: fontSize.value,
    lineHeight: 1.35,
    scrollback: 10000,
    theme: activePreset.value.theme,
  })
  const fitAddon = new FitAddon()
  const searchAddon = new SearchAddon()
  term.loadAddon(fitAddon)
  term.loadAddon(searchAddon)
  term.loadAddon(new WebLinksAddon())
  term.open(rt.mountEl)
  rt.term = term
  rt.fitAddon = fitAddon
  rt.searchAddon = searchAddon
  loadWebgl(tab.id)
  fitAddon.fit()

  term.writeln('\x1b[1;38;2;23;147;209m       /\\\x1b[0m')
  term.writeln('\x1b[1;38;2;23;147;209m      /  \\\x1b[0m      \x1b[1;36mqingci-webssh\x1b[0m \x1b[90m(Rust + russh + SFTP + Multi-Tab)\x1b[0m')
  term.writeln('\x1b[1;38;2;23;147;209m     /\\   \\\x1b[0m     \x1b[90m快捷键：\x1b[0mCtrl+Shift+F 搜索 · Ctrl+Shift+C/V 复制粘贴')
  term.writeln('\x1b[1;38;2;23;147;209m    /  __  \\\x1b[0m    \x1b[90m左侧书签支持一键「直连」，顶部支持多标签并发会话。\x1b[0m')
  term.writeln('')

  term.onData((data) => {
    if (broadcastMode.value && connectedTabCount.value >= 2) {
      const encoded = utf8Encoder.encode(data)
      for (const other of tabs) {
        const otherRt = getRuntime(other.id)
        if (other.state === 'connected' && otherRt?.ws && otherRt.ws.readyState === WebSocket.OPEN) {
          otherRt.ws.send(encoded)
        }
      }
      return
    }
    if (tab.state === 'connected' && rt.ws && rt.ws.readyState === WebSocket.OPEN) {
      rt.ws.send(utf8Encoder.encode(data))
    }
  })

  term.onSelectionChange(() => {
    if (!copyOnSelect.value) return
    const sel = term.getSelection()
    if (sel) {
      void navigator.clipboard.writeText(sel).catch(() => {})
    }
  })

  term.attachCustomKeyEventHandler((event) => {
    if (event.type !== 'keydown') return true
    const key = event.key.toLowerCase()
    if (event.ctrlKey && event.shiftKey && key === 'c') {
      const sel = term.getSelection()
      if (sel) void navigator.clipboard.writeText(sel).catch(() => {})
      return false
    }
    if (event.ctrlKey && event.shiftKey && key === 'v') {
      event.preventDefault()
      void pasteToActiveTerminal()
      return false
    }
    if (event.ctrlKey && event.shiftKey && key === 'f') {
      event.preventDefault()
      openSearch()
      return false
    }
    return true
  })

  const observer = new ResizeObserver(() => {
    if (rt.resizeRaf !== null) window.cancelAnimationFrame(rt.resizeRaf)
    rt.resizeRaf = window.requestAnimationFrame(() => {
      rt.resizeRaf = null
      syncTabSize(tab)
    })
  })
  observer.observe(rt.mountEl)
  rt.resizeObserver = observer
}

function sendTabWs(tabId: number, payload: Record<string, unknown>): void {
  const rt = getRuntime(tabId)
  if (rt?.ws && rt.ws.readyState === WebSocket.OPEN) {
    rt.ws.send(JSON.stringify(payload))
  }
}

function rejectAllSftp(rt: TabRuntime, reason: string): void {
  for (const [, pending] of rt.sftpPending) {
    window.clearTimeout(pending.timer)
    pending.reject(new Error(reason))
  }
  rt.sftpPending.clear()
}

function base64ToUint8(b64: string): Uint8Array {
  const binary = window.atob(b64)
  const out = new Uint8Array(binary.length)
  for (let i = 0; i < binary.length; i++) {
    out[i] = binary.charCodeAt(i)
  }
  return out
}

function uint8ToBase64(bytes: Uint8Array): string {
  let binary = ''
  const chunk = 0x8000
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk))
  }
  return window.btoa(binary)
}

function makeReqId(): string {
  return `sftp-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`
}

function buildSftpApi(tab: ShellTab): SftpClientApi {
  function callOp(payload: Record<string, unknown>, timeoutMs = 20_000): Promise<any> {
    const rt = getRuntime(tab.id)
    if (!rt?.ws || rt.ws.readyState !== WebSocket.OPEN || tab.state !== 'connected') {
      return Promise.reject(new Error('SSH 会话未连接'))
    }
    const reqId = makeReqId()
    return new Promise((resolve, reject) => {
      const timer = window.setTimeout(() => {
        rt.sftpPending.delete(reqId)
        reject(new Error('SFTP 请求超时'))
      }, timeoutMs)
      rt.sftpPending.set(reqId, { resolve, reject, timer })
      sendTabWs(tab.id, { ...payload, req_id: reqId })
    })
  }

  return {
    list: async (path: string) => {
      const res = await callOp({ type: 'sftp_list', path })
      return res as { path: string; entries: SftpEntry[] }
    },
    mkdir: async (path: string) => {
      await callOp({ type: 'sftp_mkdir', path })
    },
    rename: async (oldPath: string, newPath: string) => {
      await callOp({ type: 'sftp_rename', old_path: oldPath, new_path: newPath })
    },
    remove: async (path: string, isDir: boolean) => {
      await callOp({ type: 'sftp_remove', path, is_dir: isDir })
    },
    download: (path: string, onProgress?: (loaded: number, total: number) => void) => {
      const rt = getRuntime(tab.id)
      if (!rt?.ws || rt.ws.readyState !== WebSocket.OPEN || tab.state !== 'connected') {
        return Promise.reject(new Error('SSH 会话未连接'))
      }
      const reqId = makeReqId()
      return new Promise((resolve, reject) => {
        const timer = window.setTimeout(() => {
          rt.sftpPending.delete(reqId)
          reject(new Error('SFTP 下载超时'))
        }, 180_000)
        rt.sftpPending.set(reqId, { resolve, reject, timer, chunks: [], onProgress })
        sendTabWs(tab.id, { type: 'sftp_download', req_id: reqId, path })
      })
    },
    downloadArchive: (path: string, onProgress?: (loaded: number, total: number) => void) => {
      const rt = getRuntime(tab.id)
      if (!rt?.ws || rt.ws.readyState !== WebSocket.OPEN || tab.state !== 'connected') {
        return Promise.reject(new Error('SSH 会话未连接'))
      }
      const reqId = makeReqId()
      return new Promise((resolve, reject) => {
        const timer = window.setTimeout(() => {
          rt.sftpPending.delete(reqId)
          reject(new Error('SFTP 目录打包下载超时'))
        }, 240_000)
        rt.sftpPending.set(reqId, { resolve, reject, timer, chunks: [], onProgress })
        sendTabWs(tab.id, { type: 'sftp_download_archive', req_id: reqId, path })
      })
    },
    readText: async (path: string) => {
      const res = await callOp({ type: 'sftp_read_text', path }, 30_000)
      return res as { path: string; content: string; size: number; mode_octal: number }
    },
    writeText: async (path: string, content: string) => {
      await callOp({ type: 'sftp_write_text', path, content }, 30_000)
    },
    chmod: async (path: string, mode: number) => {
      await callOp({ type: 'sftp_chmod', path, mode }, 20_000)
    },
    upload: async (dirPath: string, file: File, onProgress?: (loaded: number, total: number) => void) => {
      const rt = getRuntime(tab.id)
      if (!rt?.ws || rt.ws.readyState !== WebSocket.OPEN || tab.state !== 'connected') {
        throw new Error('SSH 会话未连接')
      }
      const trimmed = dirPath.replace(/\/+$/, '')
      const remotePath = `${trimmed || ''}/${file.name}`
      const reqId = makeReqId()

      const sendStep = (payload: Record<string, unknown>, timeoutMs = 45_000) =>
        new Promise<any>((resolve, reject) => {
          const timer = window.setTimeout(() => {
            rt.sftpPending.delete(reqId)
            reject(new Error('SFTP 上传超时'))
          }, timeoutMs)
          rt.sftpPending.set(reqId, { resolve, reject, timer })
          sendTabWs(tab.id, { ...payload, req_id: reqId })
        })

      await sendStep({
        type: 'sftp_upload_start',
        path: remotePath,
        total_size: file.size,
      })

      if (file.size === 0) {
        await sendStep({ type: 'sftp_upload_chunk', offset: 0, data_b64: '', done: true })
        onProgress?.(0, 0)
        return
      }

      const buffer = new Uint8Array(await file.arrayBuffer())
      let offset = 0
      while (offset < buffer.length) {
        const end = Math.min(buffer.length, offset + UPLOAD_CHUNK_BYTES)
        const slice = buffer.subarray(offset, end)
        const done = end >= buffer.length
        await sendStep({
          type: 'sftp_upload_chunk',
          offset,
          data_b64: uint8ToBase64(slice),
          done,
        })
        offset = end
        onProgress?.(offset, buffer.length)
      }
    },
  }
}

function cleanupTabSocket(tab: ShellTab): void {
  const rt = getRuntime(tab.id)
  if (!rt) return
  rt.attempt++
  if (pasteSocket && pasteSocket === rt.ws) finishPaste()
  window.clearTimeout(rt.connectTimer)
  window.clearTimeout(rt.colorTimer)
  window.clearTimeout(rt.reconnectTimer)
  window.clearInterval(rt.sessionTimer)
  window.clearInterval(rt.pingTimer)
  rt.connectTimer = undefined
  rt.colorTimer = undefined
  rt.reconnectTimer = undefined
  rt.sessionTimer = undefined
  rt.pingTimer = undefined
  tab.elapsed = 0
  tab.rttMs = null
  rt.colorInjected = false
  rejectAllSftp(rt, '连接已断开')
  tab.sftpApi = null
  if (rt.ws) {
    const socket = rt.ws
    rt.ws = null
    socket.onopen = null
    socket.onmessage = null
    socket.onerror = null
    socket.onclose = null
    if (socket.readyState === WebSocket.OPEN || socket.readyState === WebSocket.CONNECTING) {
      socket.close(1000)
    }
  }
}

function disposeTab(tab: ShellTab): void {
  const rt = getRuntime(tab.id)
  if (!rt) return
  rt.userDisconnected = true
  cleanupTabSocket(tab)
  if (rt.resizeRaf !== null) {
    window.cancelAnimationFrame(rt.resizeRaf)
    rt.resizeRaf = null
  }
  rt.resizeObserver?.disconnect()
  rt.resizeObserver = null
  unloadWebgl(tab.id)
  try {
    rt.term?.dispose()
  } catch {
    // 忽略重复释放
  }
  rt.term = null
  rt.fitAddon = null
  rt.searchAddon = null
  tabRuntimes.delete(tab.id)
}

function disconnectTab(tab: ShellTab, notice = '已主动断开连接'): void {
  const rt = getRuntime(tab.id)
  if (rt) rt.userDisconnected = true
  cleanupTabSocket(tab)
  if (tab.state !== 'idle') {
    tab.state = 'idle'
    tab.target = ''
    tab.fingerprint = ''
    rt?.term?.writeln(`\r\n\x1b[33m[${notice}]\x1b[0m`)
  }
}

function selectTab(id: number): void {
  activeTabId.value = id
  void nextTick(() => {
    const tab = tabs.find((t) => t.id === id)
    const rt = getRuntime(id)
    if (tab) {
      syncTabSize(tab)
      rt?.term?.focus()
    }
  })
}

function addNewTab(): void {
  if (tabs.length >= MAX_TABS) {
    toast.error(`最多同时打开 ${MAX_TABS} 个终端标签`)
    return
  }
  const tab = createTab(`终端 ${tabs.length + 1}`)
  void nextTick(() => {
    const rt = getRuntime(tab.id)
    if (rt?.mountEl && !rt.term) initTabTerminal(tab)
    syncTabSize(tab)
    configOpen.value = true
  })
}

async function closeTab(id: number): Promise<void> {
  const idx = tabs.findIndex((t) => t.id === id)
  if (idx === -1) return
  const tab = tabs[idx]!
  if (tab.state !== 'idle') {
    const ok = await dialog.confirm({
      title: `关闭终端「${tab.label}」？`,
      message: '当前 SSH 会话仍在运行，关闭将断开连接。',
      tone: 'danger',
      confirmText: '断开并关闭',
    })
    if (!ok) return
  }
  disposeTab(tab)
  tabs.splice(idx, 1)
  if (tabs.length === 0) {
    const fresh = createTab('终端 1')
    void nextTick(() => {
      const rt = getRuntime(fresh.id)
      if (rt?.mountEl && !rt.term) initTabTerminal(fresh)
      configOpen.value = true
    })
  } else if (activeTabId.value === id) {
    const fallback = tabs[Math.max(0, idx - 1)]!
    selectTab(fallback.id)
  }
}

async function connectTab(tab: ShellTab, snap: ConnectSnapshot, isAutoRetry = false): Promise<void> {
  const rt = getRuntime(tab.id)
  if (!rt || tab.state === 'connecting') return
  if (!isAutoRetry) {
    tab.reconnectCount = 0
  }
  rt.userDisconnected = false
  tab.lastConnect = snap
  tab.label = snap.label || `${snap.username}@${snap.host}`
  tab.error = null
  cleanupTabSocket(tab)

  await nextTick()
  if (rt.mountEl && !rt.term) initTabTerminal(tab)
  syncTabSize(tab)

  const currentAttempt = rt.attempt
  tab.state = 'connecting'
  tab.target = `${snap.username}@${snap.host}:${snap.port}`
  tab.fingerprint = ''
  rt.connectTimer = window.setTimeout(() => {
    if (rt.attempt !== currentAttempt || tab.state !== 'connecting') return
    tab.error = '连接超时，请检查网络和主机状态后重试'
    disconnectTab(tab, '连接超时')
  }, 30_000)

  if (!isAutoRetry) rt.term?.reset()
  rt.term?.writeln(
    `\x1b[90m正在${isAutoRetry ? '尝试自动重连' : '向网关申请一次性加密票据并连接'} ${tab.target} …\x1b[0m`,
  )

  let socket: WebSocket
  let ticket: string
  try {
    const ticketRes = await issueSshTicket({
      host_id: snap.host_id,
      jump_host_id: snap.jump_host_id,
      host: snap.host,
      port: snap.port,
      username: snap.username,
      auth_type: snap.auth_type,
      password: snap.auth_type === 'password' && snap.password ? snap.password : undefined,
      private_key: snap.auth_type === 'key' && snap.private_key ? snap.private_key : undefined,
      passphrase: snap.auth_type === 'key' && snap.passphrase ? snap.passphrase : undefined,
      cols: rt.term?.cols ?? 100,
      rows: rt.term?.rows ?? 30,
    })
    if (rt.attempt !== currentAttempt) return
    ticket = ticketRes.ticket
    socket = new WebSocket(shellWsUrl(ticketRes.ws_path))
  } catch (err) {
    if (rt.attempt !== currentAttempt) return
    cleanupTabSocket(tab)
    tab.state = 'idle'
    tab.target = ''
    const msg = err instanceof Error ? err.message : '申请连接票据失败'
    tab.error = msg
    rt.term?.writeln(`\r\n\x1b[31m[错误] ${msg}\x1b[0m`)
    return
  }

  socket.binaryType = 'arraybuffer'
  rt.ws = socket

  socket.onopen = () => {
    socket.send(JSON.stringify({ type: 'auth', ticket }))
    sendTabWs(tab.id, { type: 'ping', ts: Date.now() })
    rt.pingTimer = window.setInterval(() => {
      sendTabWs(tab.id, { type: 'ping', ts: Date.now() })
    }, 15_000)
  }

  socket.onmessage = (event) => {
    if (event.data instanceof ArrayBuffer) {
      rt.term?.write(new Uint8Array(event.data))
      if (autoColorShell.value && !rt.colorInjected && tab.state === 'connected') {
        rt.colorInjected = true
        rt.colorTimer = window.setTimeout(() => {
          if (rt.ws === socket && socket.readyState === WebSocket.OPEN) {
            socket.send(utf8Encoder.encode(SHELL_COLOR_INIT_CMD))
          }
        }, 350)
      }
      return
    }
    let msg: Record<string, any>
    try {
      msg = JSON.parse(String(event.data)) as Record<string, any>
    } catch {
      return
    }
    const type = msg.type
    if (type === 'pong' && typeof msg.ts === 'number') {
      const rtt = Date.now() - msg.ts
      if (rtt >= 0 && rtt < 60_000) tab.rttMs = rtt
      return
    }
    if (type === 'ready' && tab.state === 'connecting') {
      window.clearTimeout(rt.connectTimer)
      tab.reconnectCount = 0
      const started = Date.now()
      rt.sessionTimer = window.setInterval(() => {
        tab.elapsed = Math.floor((Date.now() - started) / 1000)
      }, 1000)
      tab.state = 'connected'
      if (typeof msg.target === 'string') tab.target = msg.target
      if (typeof msg.fingerprint === 'string') tab.fingerprint = msg.fingerprint
      tab.sftpApi = buildSftpApi(tab)
      configOpen.value = false
      rt.term?.clear()
      void nextTick(() => {
        syncTabSize(tab)
        if (activeTabId.value === tab.id) rt.term?.focus()
      })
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
      return
    }
    if (type === 'sftp_list_result') {
      const pending = rt.sftpPending.get(String(msg.req_id))
      if (pending) {
        window.clearTimeout(pending.timer)
        rt.sftpPending.delete(String(msg.req_id))
        pending.resolve({ path: msg.path, entries: msg.entries })
      }
      return
    }
    if (type === 'sftp_op_result') {
      const pending = rt.sftpPending.get(String(msg.req_id))
      if (pending) {
        window.clearTimeout(pending.timer)
        rt.sftpPending.delete(String(msg.req_id))
        pending.resolve(msg)
      }
      return
    }
    if (type === 'sftp_download_chunk') {
      const pending = rt.sftpPending.get(String(msg.req_id))
      if (pending && pending.chunks) {
        if (msg.data_b64) {
          pending.chunks.push(base64ToUint8(String(msg.data_b64)))
        }
        pending.name = String(msg.name || pending.name || 'download')
        pending.totalSize = Number(msg.total_size || 0)
        pending.onProgress?.(Number(msg.offset || 0), pending.totalSize)
        if (msg.done) {
          window.clearTimeout(pending.timer)
          rt.sftpPending.delete(String(msg.req_id))
          const blob = new Blob(pending.chunks as BlobPart[], { type: 'application/octet-stream' })
          pending.resolve({ name: pending.name, blob })
        }
      }
      return
    }
    if (type === 'sftp_file_content') {
      const pending = rt.sftpPending.get(String(msg.req_id))
      if (pending) {
        window.clearTimeout(pending.timer)
        rt.sftpPending.delete(String(msg.req_id))
        pending.resolve({
          path: String(msg.path || ''),
          content: String(msg.content || ''),
          size: Number(msg.size || 0),
          mode_octal: Number(msg.mode_octal ?? 0o644),
        })
      }
      return
    }
    if (type === 'sftp_error') {
      const pending = rt.sftpPending.get(String(msg.req_id))
      if (pending) {
        window.clearTimeout(pending.timer)
        rt.sftpPending.delete(String(msg.req_id))
        pending.reject(new Error(String(msg.message || 'SFTP 操作失败')))
      }
      return
    }
    if (type === 'error' && typeof msg.message === 'string') {
      tab.error = msg.message
      rt.term?.writeln(`\r\n\x1b[31m[错误] ${msg.message}\x1b[0m`)
      return
    }
    if (type === 'closed') {
      cleanupTabSocket(tab)
      const reason = typeof msg.reason === 'string' ? msg.reason : '连接已关闭'
      rt.term?.writeln(`\r\n\x1b[33m[${reason}]\x1b[0m`)
      tab.state = 'idle'
      tab.target = ''
      tab.fingerprint = ''
    }
  }

  socket.onerror = () => {
    tab.error = 'WebSocket 网关连接失败，请确认 Rust 网关 (:8001) 已启动'
  }

  socket.onclose = (event) => {
    if (rt.ws !== socket) return
    const wasConnected = tab.state === 'connected'
    cleanupTabSocket(tab)
    if (tab.state !== 'idle') {
      tab.state = 'idle'
      tab.target = ''
      tab.fingerprint = ''
      if (event.code === 4429) {
        tab.error = '并发 SSH 会话已达上限，请先关闭其他终端标签页'
      } else if (event.code !== 1000 && !rt.userDisconnected) {
        rt.term?.writeln(`\r\n\x1b[33m[连接异常断开 (code ${event.code})]\x1b[0m`)
        if (wasConnected && autoReconnect.value && tab.lastConnect && tab.reconnectCount < MAX_RECONNECT) {
          tab.reconnectCount++
          const delay = 2 ** tab.reconnectCount * 1000
          rt.term?.writeln(`\x1b[90m将在 ${delay / 1000}s 后自动重连（${tab.reconnectCount}/${MAX_RECONNECT}）…\x1b[0m`)
          const targetSnap = tab.lastConnect
          rt.reconnectTimer = window.setTimeout(() => {
            void connectTab(tab, targetSnap, true)
          }, delay)
        } else if (!tab.error) {
          tab.error = `连接异常断开（${event.code}），可点击「重连」恢复`
        }
      }
    }
  }
}

async function connectFromForm(): Promise<void> {
  const host = form.host.trim()
  const username = form.username.trim()
  const port = form.port
  if (!Number.isInteger(port) || port < 1 || port > 65535) {
    toast.error('端口应为 1 至 65535 的整数')
    return
  }
  if (!host || !username) {
    toast.error('请填写主机地址和用户名')
    return
  }
  let tab = activeTab.value
  if (!tab) {
    tab = createTab(form.name.trim() || `${username}@${host}`)
  } else if (tab.state === 'connected') {
    const confirmed = await dialog.confirm({
      title: '断开当前标签并重新连接？',
      message: `当前标签正在连接 ${tab.target}，如需并发连接请先点击「＋」新建标签。`,
      confirmText: '重新连接',
      cancelText: '取消',
    })
    if (!confirmed) return
  }
  await connectTab(tab, {
    host_id: selectedHostId.value,
    jump_host_id: form.jump_host_id,
    host,
    port,
    username,
    auth_type: form.auth_type,
    password: form.auth_type === 'password' && form.secret ? form.secret : undefined,
    private_key: form.auth_type === 'key' && form.secret ? form.secret : undefined,
    passphrase: form.auth_type === 'key' && form.passphrase ? form.passphrase : undefined,
    label: form.name.trim() || `${username}@${host}`,
  })
}

async function quickConnectHost(item: SshHost): Promise<void> {
  if (!item.has_secret) {
    await selectHost(item)
    configOpen.value = true
    toast.error('该书签未保存凭据，请在上方填写密码/私钥后连接')
    return
  }
  let targetTab = activeTab.value
  if (!targetTab || targetTab.state !== 'idle') {
    if (tabs.length >= MAX_TABS) {
      toast.error(`最多同时打开 ${MAX_TABS} 个终端标签`)
      return
    }
    targetTab = createTab(item.name)
  }
  applyHostToForm(item)
  await connectTab(targetTab, {
    host_id: item.id,
    jump_host_id: item.jump_host_id,
    host: item.host,
    port: item.port,
    username: item.username,
    auth_type: item.auth_type,
    label: item.name,
  })
}

function reconnectActive(): void {
  const tab = activeTab.value
  if (!tab) return
  if (tab.lastConnect) {
    void connectTab(tab, tab.lastConnect)
  } else {
    void connectFromForm()
  }
}

// ---------------- 工具栏动作 ----------------
function selectTheme(id: string): void {
  activeThemeId.value = id
  themeMenuOpen.value = false
  savePref(THEME_KEY, id)
  for (const tab of tabs) {
    const rt = getRuntime(tab.id)
    if (rt?.term) rt.term.options.theme = activePreset.value.theme
  }
  if (activeTab.value) getRuntime(activeTab.value.id)?.term?.focus()
}

function adjustFontSize(delta: number): void {
  const next = Math.min(20, Math.max(12, fontSize.value + delta))
  if (next === fontSize.value) return
  fontSize.value = next
  savePref(FONT_SIZE_KEY, String(next))
  for (const tab of tabs) {
    const rt = getRuntime(tab.id)
    if (rt?.term) rt.term.options.fontSize = next
  }
  if (activeTab.value) {
    syncTabSize(activeTab.value)
    getRuntime(activeTab.value.id)?.term?.focus()
  }
}

function toggleSidebar(): void {
  sidebarOpen.value = !sidebarOpen.value
  savePref(SIDEBAR_KEY, sidebarOpen.value ? '1' : '0')
  window.setTimeout(() => {
    if (activeTab.value) syncTabSize(activeTab.value)
  }, 60)
}

function toggleConfig(): void {
  configOpen.value = !configOpen.value
  window.setTimeout(() => {
    if (activeTab.value) syncTabSize(activeTab.value)
  }, 60)
}

function toggleSidePanel(panel: 'sftp' | 'snippets'): void {
  sidePanel.value = sidePanel.value === panel ? 'none' : panel
  window.setTimeout(() => {
    if (activeTab.value) syncTabSize(activeTab.value)
  }, 60)
}

function toggleAutoColorShell(): void {
  autoColorShell.value = !autoColorShell.value
  savePref(AUTO_COLOR_KEY, autoColorShell.value ? '1' : '0')
  if (activeTab.value) getRuntime(activeTab.value.id)?.term?.focus()
}

function toggleWebgl(): void {
  webglEnabled.value = !webglEnabled.value
  savePref(WEBGL_KEY, webglEnabled.value ? '1' : '0')
  for (const tab of tabs) {
    if (webglEnabled.value) loadWebgl(tab.id)
    else unloadWebgl(tab.id)
  }
  toast.success(webglEnabled.value ? '已启用 WebGL 渲染加速' : '已切换为标准渲染')
}

function toggleCopyOnSelect(): void {
  copyOnSelect.value = !copyOnSelect.value
  savePref(COPY_ON_SELECT_KEY, copyOnSelect.value ? '1' : '0')
}

function toggleAutoReconnect(): void {
  autoReconnect.value = !autoReconnect.value
  savePref(AUTO_RECONNECT_KEY, autoReconnect.value ? '1' : '0')
}

function toggleDangerGuard(): void {
  dangerGuard.value = !dangerGuard.value
  savePref(DANGER_GUARD_KEY, dangerGuard.value ? '1' : '0')
  toast.success(dangerGuard.value ? '已开启高危命令确认保护' : '已关闭高危命令确认保护')
}

function toggleBroadcastMode(): void {
  if (connectedTabCount.value < 2) {
    toast.error('至少需要 2 个已连接终端标签页才能开启广播输入')
    return
  }
  broadcastMode.value = !broadcastMode.value
  toast.success(
    broadcastMode.value
      ? `已开启广播输入（将同步发送至 ${connectedTabCount.value} 个终端）`
      : '已关闭广播输入',
  )
}

async function confirmIfDangerous(text: string, label: string): Promise<boolean> {
  if (!dangerGuard.value || !DANGER_CMD_RE.test(text)) return true
  const preview = text.trim().slice(0, 160)
  return dialog.confirm({
    title: `检测到高危命令（${label}）`,
    message: `即将发送可能造成不可逆影响的命令：\n${preview}\n\n确定继续执行吗？`,
    tone: 'danger',
    confirmText: '仍然执行',
    cancelText: '取消',
  })
}

function sendTextToTargetTabs(text: string, activeOnly = false): void {
  const encoded = utf8Encoder.encode(text)
  if (!activeOnly && broadcastMode.value && connectedTabCount.value >= 2) {
    for (const t of tabs) {
      const r = getRuntime(t.id)
      if (t.state === 'connected' && r?.ws && r.ws.readyState === WebSocket.OPEN) {
        r.ws.send(encoded)
      }
    }
    if (activeTab.value) getRuntime(activeTab.value.id)?.term?.focus()
    return
  }
  const tab = activeTab.value
  const rt = tab ? getRuntime(tab.id) : undefined
  if (tab && rt && tab.state === 'connected' && rt.ws && rt.ws.readyState === WebSocket.OPEN) {
    rt.ws.send(encoded)
    rt.term?.focus()
  }
}

function applyShellColors(): void {
  const tab = activeTab.value
  const rt = tab ? getRuntime(tab.id) : undefined
  if (!tab || !rt || tab.state !== 'connected' || !rt.ws || rt.ws.readyState !== WebSocket.OPEN) {
    toast.error('请先连接终端后再应用彩色命令')
    return
  }
  rt.ws.send(utf8Encoder.encode(SHELL_COLOR_INIT_CMD))
  rt.term?.focus()
  toast.success('已为当前会话开启彩色提示符与命令高亮')
}

async function runSnippetInTerminal(command: string, autoEnter: boolean): Promise<void> {
  const tab = activeTab.value
  const rt = tab ? getRuntime(tab.id) : undefined
  if (!tab || !rt || tab.state !== 'connected' || !rt.ws || rt.ws.readyState !== WebSocket.OPEN) {
    toast.error('请先连接终端')
    return
  }
  if (!(await confirmIfDangerous(command, '快捷命令'))) return
  const text = autoEnter ? `${command}\n` : command
  sendTextToTargetTabs(text)
}

function insertPathIntoTerminal(quotedPath: string): void {
  const tab = activeTab.value
  const rt = tab ? getRuntime(tab.id) : undefined
  if (!tab || !rt || tab.state !== 'connected' || !rt.ws || rt.ws.readyState !== WebSocket.OPEN) return
  rt.ws.send(utf8Encoder.encode(`${quotedPath} `))
  rt.term?.focus()
}

function exportSessionLog(): void {
  const tab = activeTab.value
  const rt = tab ? getRuntime(tab.id) : undefined
  if (!tab || !rt?.term) return
  const buf = rt.term.buffer.active
  const lines: string[] = []
  for (let i = 0; i < buf.length; i++) {
    const line = buf.getLine(i)
    if (line) lines.push(line.translateToString(true))
  }
  while (lines.length && !lines[lines.length - 1]?.trim()) {
    lines.pop()
  }
  const content = lines.join('\n') + '\n'
  const blob = new Blob([content], { type: 'text/plain;charset=utf-8' })
  const url = URL.createObjectURL(blob)
  const a = document.createElement('a')
  const safeName = (tab.label || 'session').replace(/[^a-zA-Z0-9._-]+/g, '_')
  a.href = url
  a.download = `${safeName}-${new Date().toISOString().slice(0, 19).replace(/[:T]/g, '-')}.log`
  document.body.appendChild(a)
  a.click()
  a.remove()
  URL.revokeObjectURL(url)
  toast.success('会话日志已导出')
}

function openSearch(): void {
  searchOpen.value = true
  void nextTick(() => searchInputRef.value?.focus())
}

function closeSearch(): void {
  searchOpen.value = false
  if (activeTab.value) {
    const rt = getRuntime(activeTab.value.id)
    rt?.searchAddon?.clearDecorations()
    rt?.term?.focus()
  }
}

function runSearch(direction: 'next' | 'prev'): void {
  const rt = activeTab.value ? getRuntime(activeTab.value.id) : undefined
  const addon = rt?.searchAddon
  if (!addon || !searchQuery.value) return
  const opts = { caseSensitive: searchCase.value, regex: searchRegex.value }
  if (direction === 'next') addon.findNext(searchQuery.value, opts)
  else addon.findPrevious(searchQuery.value, opts)
}

function clearScreen(): void {
  if (!activeTab.value) return
  const rt = getRuntime(activeTab.value.id)
  rt?.term?.clear()
  rt?.term?.focus()
}

// ---------------- 粘贴确认 ----------------
const pasteDialog = ref<HTMLDialogElement | null>(null)
const pasteText = ref('')
const pendingLines = computed(() => pasteText.value.split(/\r\n?|\n/).length)
let pasteSocket: WebSocket | null = null
let pasteTabId: number | null = null

function finishPaste(send = false): void {
  const text = pasteText.value
  const target = pasteSocket
  const tabId = pasteTabId
  pasteSocket = null
  pasteTabId = null
  pasteText.value = ''
  pasteDialog.value?.close()
  const rt = tabId !== null ? getRuntime(tabId) : undefined
  if (send && rt && target && target === rt.ws && target.readyState === WebSocket.OPEN) {
    rt.term?.paste(text)
  }
  if (rt && target === rt.ws) rt.term?.focus()
}

async function requestPaste(text: string, tab: ShellTab | null): Promise<void> {
  if (!text || !tab || pasteSocket || tab.state !== 'connected') return
  const rt = getRuntime(tab.id)
  if (!rt?.ws || rt.ws.readyState !== WebSocket.OPEN) return
  if (!(await confirmIfDangerous(text, '粘贴内容'))) return
  if (!/[\r\n\x1b]/.test(text) && text.length <= 500) {
    rt.term?.paste(text)
    rt.term?.focus()
    return
  }
  pasteText.value = text
  pasteSocket = rt.ws
  pasteTabId = tab.id
  pasteDialog.value?.showModal()
}

function onPaste(event: ClipboardEvent): void {
  event.preventDefault()
  event.stopPropagation()
  requestPaste(event.clipboardData?.getData('text/plain') ?? '', activeTab.value)
}

async function pasteToActiveTerminal(): Promise<void> {
  const tab = activeTab.value
  try {
    requestPaste(await navigator.clipboard.readText(), tab)
  } catch {
    toast.error('无法读取剪贴板，请使用 Ctrl+Shift+V 或检查浏览器权限')
  }
}

function onTerminalContextMenu(): void {
  const tab = activeTab.value
  const rt = tab ? getRuntime(tab.id) : undefined
  if (!rt?.term) return
  const sel = rt.term.getSelection()
  if (sel) {
    void navigator.clipboard.writeText(sel).then(() => {
      toast.success('已复制选中文本')
      rt.term?.clearSelection()
    }).catch(() => {})
    return
  }
  void pasteToActiveTerminal()
}

// ---------------- 书签 CRUD ----------------
async function loadHosts(silent = false): Promise<void> {
  if (!silent && hosts.value.length === 0) loadingHosts.value = true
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
    form.group_name = item.group_name || '默认'
    form.host = item.host
    form.port = item.port
    form.username = item.username
    form.auth_type = item.auth_type
    form.secret = ''
    form.passphrase = ''
    form.jump_host_id = item.jump_host_id
    formDirty.value = false
  } finally {
    hydratingForm = false
  }
}

async function selectHost(item: SshHost): Promise<void> {
  if (selectedHostId.value === item.id && !formDirty.value) {
    configOpen.value = true
    return
  }
  if (!(await confirmDiscardFormIfNeeded())) return
  applyHostToForm(item)
  configOpen.value = true
}

function clearFormFields(): void {
  hydratingForm = true
  try {
    selectedHostId.value = null
    form.name = ''
    form.group_name = '默认'
    form.host = ''
    form.port = 22
    form.username = 'root'
    form.auth_type = 'password'
    form.secret = ''
    form.passphrase = ''
    form.jump_host_id = null
    formDirty.value = false
  } finally {
    hydratingForm = false
  }
}

async function resetForm(): Promise<void> {
  if (!(await confirmDiscardFormIfNeeded())) return
  clearFormFields()
  configOpen.value = true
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
        group_name: form.group_name.trim() || '默认',
        host,
        port: Number(form.port) || 22,
        username,
        auth_type: form.auth_type,
        secret: form.secret ? form.secret : undefined,
        passphrase: form.auth_type === 'key' && form.passphrase ? form.passphrase : undefined,
        jump_host_id: form.jump_host_id,
      })
      await loadHosts(true)
      applyHostToForm(updated)
      toast.success('已更新主机书签')
    } else {
      const created = await createSshHost({
        name,
        group_name: form.group_name.trim() || '默认',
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

async function copyTunnelCmd(): Promise<void> {
  const cmd = 'ssh -N -f -R 0.0.0.0:2222:127.0.0.1:22 root@你的云服务器IP'
  try {
    await navigator.clipboard.writeText(cmd)
    toast.success('已复制反向隧道命令')
  } catch {
    toast.error('复制失败，请手动选中复制')
  }
}

// ---------------- 全屏与全局监听 ----------------
async function toggleFullscreen(): Promise<void> {
  const el = termStageRef.value
  if (!el) return
  try {
    if (document.fullscreenElement === el) await document.exitFullscreen()
    else await el.requestFullscreen()
  } catch {
    isFullscreen.value = !isFullscreen.value
  }
  await nextTick()
  if (activeTab.value) syncTabSize(activeTab.value)
}

function onFullscreenChange(): void {
  isFullscreen.value = document.fullscreenElement === termStageRef.value
  window.setTimeout(() => {
    if (activeTab.value) syncTabSize(activeTab.value)
  }, 60)
}

function onDocClick(event: MouseEvent): void {
  if (!themeMenuOpen.value) return
  if (themeMenuRef.value && !themeMenuRef.value.contains(event.target as Node)) {
    themeMenuOpen.value = false
  }
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape' && isFullscreen.value && !document.fullscreenElement) {
    isFullscreen.value = false
    void nextTick(() => {
      if (activeTab.value) syncTabSize(activeTab.value)
    })
  }
}

function beforeUnload(event: BeforeUnloadEvent): void {
  if (!anyActiveSession.value && !formDirty.value) return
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
  createTab('终端 1')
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
  for (const tab of [...tabs]) disposeTab(tab)
})

onBeforeRouteLeave(async () => {
  if (anyActiveSession.value) {
    return dialog.confirm({
      title: '尚有 SSH 会话正在运行',
      message: formDirty.value
        ? '离开会断开所有终端标签并丢弃未保存的主机配置，确定离开吗？'
        : '离开页面将断开所有活跃的终端连接，确定离开吗？',
      tone: 'danger',
      confirmText: '断开并离开',
      cancelText: '留在此页',
    })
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
      <div class="head__left">
        <h1 class="title">远程终端</h1>
        <button class="button button--sm" type="button" @click="toggleSidebar">
          {{ sidebarOpen ? '隐藏书签' : '显示书签' }}
        </button>
        <button class="button button--sm" type="button" @click="toggleConfig">
          {{ configOpen ? '收起配置' : '连接配置' }}
        </button>
      </div>
      <div class="head__status" :class="`is-${activeTab?.state ?? 'idle'}`">
        <span class="head__dot" aria-hidden="true" />
        <span>{{ statusLabel }}</span>
        <span v-if="activeTab?.rttMs !== null && activeTab?.state === 'connected'" class="mono rtt-badge" :class="rttClass(activeTab.rttMs)">
          {{ activeTab.rttMs }} ms
        </span>
      </div>
    </div>

    <div class="workspace" :class="{ 'is-collapsed': !sidebarOpen }">
      <!-- 左侧：常用主机书签 -->
      <aside v-show="sidebarOpen" :inert="savingHost" class="hosts" aria-label="常用主机">
        <div class="hosts__head">
          <h2 class="hosts__title">常用主机</h2>
          <button class="link" type="button" @click="resetForm">＋ 新建</button>
        </div>

        <input
          v-if="hosts.length"
          v-model="hostSearch"
          class="field__input host-filter"
          type="search"
          aria-label="搜索主机"
          placeholder="备注、分组、地址或用户名"
        />
        <div v-if="hostGroups.length > 2" class="host-groups" role="group" aria-label="主机分组筛选">
          <button
            v-for="grp in hostGroups"
            :key="grp"
            type="button"
            class="host-group-chip"
            :class="{ 'is-active': activeHostGroup === grp }"
            @click="activeHostGroup = grp"
          >
            {{ grp }}
          </button>
        </div>
        <p v-if="hostError" class="hosts__empty" role="alert">
          {{ hostError }} <button type="button" class="link" @click="loadHosts()">重试</button>
        </p>
        <p v-if="loadingHosts" class="hosts__empty">加载中…</p>
        <p v-else-if="!hosts.length && !hostError" class="hosts__empty">
          还没有保存的主机，可在右侧填写后保存为常用主机。
        </p>
        <p v-else-if="hostSearch && !visibleHosts.length" class="hosts__empty">
          没有匹配的主机 <button class="link" type="button" @click="hostSearch = ''">清除搜索</button>
        </p>
        <ul v-else class="hosts__list">
          <li
            v-for="item in visibleHosts"
            :key="item.id"
            class="host-card"
            :class="{ 'is-active': selectedHostId === item.id }"
          >
            <button
              class="host-card__select"
              type="button"
              title="单击编辑配置，双击一键直连"
              @click="selectHost(item)"
              @dblclick="quickConnectHost(item)"
            >
              <span class="host-card__name">{{ item.name }}</span>
              <span class="host-card__addr mono">
                {{ item.username }}@{{ item.host }}:{{ item.port }}
              </span>
              <span class="host-card__tag">
                <template v-if="item.group_name && item.group_name !== '默认'">[{{ item.group_name }}] · </template>
                {{ item.auth_type === 'key' ? '私钥' : '密码' }}
                {{ item.has_secret ? '· 已存' : '· 手填' }}
                {{ item.host_key_fingerprint ? '· 指纹' : '' }}
                {{ item.jump_host_id ? `· 经 ${hostNameById(item.jump_host_id)}` : '' }}
              </span>
            </button>
            <div class="host-card__ops">
              <button
                class="link host-card__go"
                type="button"
                title="在新标签/当前空闲标签一键连接"
                @click="quickConnectHost(item)"
              >
                直连
              </button>
              <button
                class="host-card__del link link--danger"
                type="button"
                :disabled="deletingHostId === item.id"
                @click="removeBookmark(item)"
              >
                {{ deletingHostId === item.id ? '…' : '删' }}
              </button>
            </div>
          </li>
        </ul>
      </aside>

      <!-- 右侧：连接配置 + 多标签沉浸式终端舞台 -->
      <div class="main">
        <form v-show="configOpen" :inert="savingHost" class="connect-card" @submit.prevent="connectFromForm">
          <div class="connect-grid">
            <label class="field">
              <span class="field__label">备注名（保存书签用）</span>
              <input v-model="form.name" class="field__input" type="text" placeholder="例如：腾讯云主站" />
            </label>
            <label class="field">
              <span class="field__label">分组</span>
              <input v-model="form.group_name" class="field__input" type="text" maxlength="40" placeholder="默认 / 生产 / 测试" />
            </label>
            <label class="field">
              <span class="field__label">主机地址 *</span>
              <input v-model="form.host" class="field__input mono" type="text" required placeholder="IP 或域名，如 1.2.3.4" />
            </label>
            <label class="field">
              <span class="field__label">端口</span>
              <input v-model.number="form.port" class="field__input mono" type="number" min="1" max="65535" />
            </label>
            <label class="field">
              <span class="field__label">用户名 *</span>
              <input v-model="form.username" class="field__input mono" type="text" required placeholder="root" />
            </label>
            <div class="field">
              <span class="field__label">认证方式</span>
              <SelectField
                :model-value="form.auth_type"
                :options="authOptions"
                @update:model-value="form.auth_type = $event === 'key' ? 'key' : 'password'"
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
                登录密码（支持 keyboard-interactive PAM 回退）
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
              <input v-model="form.passphrase" class="field__input" type="password" autocomplete="off" placeholder="可选" />
            </label>
          </div>

          <p v-if="activeTab?.error" class="hint hint--error">{{ activeTab.error }}</p>

          <div class="connect-actions">
            <button class="button button--primary" type="submit" :disabled="activeTab?.state === 'connecting'">
              {{
                activeTab?.state === 'connecting'
                  ? '连接中…'
                  : activeTab?.state === 'connected'
                    ? '重新连接当前标签'
                    : '连接终端'
              }}
            </button>
            <button
              v-if="activeTab && activeTab.state !== 'idle'"
              class="button"
              type="button"
              @click="disconnectTab(activeTab)"
            >
              {{ activeTab.state === 'connecting' ? '取消连接' : '断开' }}
            </button>
            <button class="button" type="button" :disabled="savingHost" @click="saveBookmark">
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
          <details class="lan-guide lan-guide--inline">
            <summary class="lan-guide__summary">连接本地局域网虚拟机（192.168.x.x）？</summary>
            <div class="lan-guide__body">
              <p>云服务器无法直连私网 IP，推荐使用 Tailscale / WireGuard 组网，或在本地执行 SSH 反向隧道：</p>
              <div class="lan-guide__cmd">
                <code class="mono">ssh -N -f -R 0.0.0.0:2222:127.0.0.1:22 root@你的云服务器IP</code>
                <button class="link" type="button" @click="copyTunnelCmd">复制</button>
              </div>
            </div>
          </details>
        </form>

        <!-- 沉浸式多标签终端舞台 -->
        <section
          ref="termStageRef"
          class="terminal-stage"
          :class="{ 'is-fullscreen': isFullscreen, 'is-expanded': !configOpen }"
          :style="{ background: activePreset.stageBg }"
          aria-label="SSH 终端窗口"
        >
          <!-- 标签栏 -->
          <div class="tab-bar" :style="{ background: activePreset.barBg }">
            <div class="tab-list" role="tablist" aria-label="SSH 会话标签">
              <div
                v-for="tab in tabs"
                :key="tab.id"
                class="tab-item"
                :class="{ 'is-active': tab.id === activeTabId }"
                role="tab"
                :aria-selected="tab.id === activeTabId"
              >
                <button class="tab-item__btn" type="button" @click="selectTab(tab.id)">
                  <span class="tab-dot" :class="`is-${tab.state}`" aria-hidden="true" />
                  <span class="tab-item__label">{{ tab.label }}</span>
                </button>
                <button
                  class="tab-item__close"
                  type="button"
                  :aria-label="`关闭 ${tab.label}`"
                  @click.stop="closeTab(tab.id)"
                >
                  ×
                </button>
              </div>
              <button
                class="tab-add"
                type="button"
                title="新建终端标签（最多 5 个）"
                :disabled="tabs.length >= MAX_TABS"
                @click="addNewTab"
              >
                ＋
              </button>
            </div>
            <div v-if="activeTab?.state === 'connected'" class="tab-meta mono">
              <span>{{ formatDuration(activeTab.elapsed) }}</span>
              <span v-if="activeTab.rttMs !== null" :class="rttClass(activeTab.rttMs)">
                {{ activeTab.rttMs }}ms
              </span>
            </div>
          </div>

          <!-- 工具栏 -->
          <div class="terminal-bar" :style="{ background: activePreset.barBg, color: activePreset.barFg }">
            <span class="terminal-bar__title mono">
              {{ activeTab?.target || '未连接' }}
              <template v-if="activeTab?.fingerprint"> · {{ activeTab.fingerprint }}</template>
            </span>
            <div class="terminal-bar__actions">
              <div ref="themeMenuRef" class="theme-dropdown">
                <button
                  class="theme-trigger"
                  type="button"
                  :aria-expanded="themeMenuOpen"
                  aria-haspopup="listbox"
                  @click.stop="themeMenuOpen = !themeMenuOpen"
                >
                  <span class="theme-chip__dot" :style="{ background: activePreset.swatch }" aria-hidden="true" />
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
                      <span class="theme-chip__dot" :style="{ background: preset.swatch }" aria-hidden="true" />
                      <span class="theme-menu__label">{{ preset.label }}</span>
                      <span v-if="activeThemeId === preset.id" class="theme-menu__check" aria-hidden="true">✓</span>
                    </button>
                  </li>
                </ul>
              </div>

              <button class="theme-chip" :class="{ 'is-active': autoColorShell }" type="button" title="连接后自动开启 Arch 彩色提示符" @click="toggleAutoColorShell">
                {{ autoColorShell ? '✓ 彩显' : '彩显' }}
              </button>
              <button class="theme-chip" :class="{ 'is-active': webglEnabled }" type="button" title="切换 WebGL GPU 加速渲染（不支持时自动降级）" @click="toggleWebgl">
                WebGL
              </button>
              <button class="theme-chip" :class="{ 'is-active': copyOnSelect }" type="button" title="鼠标选中文本时自动复制到剪贴板" @click="toggleCopyOnSelect">
                选即复制
              </button>
              <button class="theme-chip" :class="{ 'is-active': autoReconnect }" type="button" title="意外断线时自动指数退避重连（最多 3 次）" @click="toggleAutoReconnect">
                自动重连
              </button>
              <button class="theme-chip" :class="{ 'is-active': dangerGuard }" type="button" title="粘贴或执行高危命令（如 rm -rf /、mkfs、reboot）时二次确认" @click="toggleDangerGuard">
                {{ dangerGuard ? '✓ 高危保护' : '高危保护' }}
              </button>
              <button
                v-if="connectedTabCount >= 2"
                class="theme-chip"
                :class="{ 'is-broadcast': broadcastMode }"
                type="button"
                title="将输入与快捷命令同步发送至所有已连接终端"
                @click="toggleBroadcastMode"
              >
                {{ broadcastMode ? `● 广播中(${connectedTabCount})` : '广播输入' }}
              </button>

              <span class="terminal-bar__sep" aria-hidden="true" />
              <button class="link" :class="{ 'is-panel-on': sidePanel === 'sftp' }" type="button" @click="toggleSidePanel('sftp')">
                SFTP 文件
              </button>
              <button class="link" :class="{ 'is-panel-on': sidePanel === 'snippets' }" type="button" @click="toggleSidePanel('snippets')">
                快捷命令
              </button>
              <button class="link" type="button" title="终端内搜索 (Ctrl+Shift+F)" @click="openSearch">
                搜索
              </button>
              <button v-if="activeTab?.state === 'connected'" class="link" type="button" @click="applyShellColors">
                重新彩显
              </button>

              <span class="terminal-bar__sep" aria-hidden="true" />
              <button class="link" type="button" title="缩小字号" :disabled="fontSize <= 12" @click="adjustFontSize(-1)">A-</button>
              <button class="link" type="button" title="放大字号" :disabled="fontSize >= 20" @click="adjustFontSize(1)">A+</button>
              <button class="link" type="button" title="导出当前终端缓存日志" @click="exportSessionLog">日志</button>
              <button v-if="activeTab?.state === 'connected'" class="link" type="button" title="Ctrl+Shift+V" @click="pasteToActiveTerminal">粘贴</button>
              <button v-if="activeTab?.state === 'connected'" class="link" type="button" @click="disconnectTab(activeTab)">断开</button>
              <button v-else-if="activeTab?.state === 'idle' && (activeTab.lastConnect || (form.host.trim() && form.username.trim()))" class="link" type="button" @click="reconnectActive">重连</button>
              <button class="link" type="button" @click="clearScreen">清屏</button>
              <button class="link" type="button" @click="toggleFullscreen">{{ isFullscreen ? '退出全屏' : '全屏' }}</button>
            </div>
          </div>

          <!-- 终端主体 + 可选右侧 SFTP / 快捷命令抽屉 -->
          <div class="terminal-body">
            <div class="terminal-pane" @paste.capture="onPaste" @contextmenu.prevent="onTerminalContextMenu">
              <!-- 搜索浮条 -->
              <form v-if="searchOpen" class="search-bar" @submit.prevent="runSearch('next')">
                <input
                  ref="searchInputRef"
                  v-model="searchQuery"
                  class="search-bar__input mono"
                  type="search"
                  placeholder="搜索终端输出…"
                  aria-label="搜索终端输出"
                  @keydown.esc.prevent="closeSearch"
                />
                <label class="search-opt" title="区分大小写">
                  <input v-model="searchCase" type="checkbox" /> Aa
                </label>
                <label class="search-opt" title="正则表达式">
                  <input v-model="searchRegex" type="checkbox" /> .*
                </label>
                <button class="link" type="button" aria-label="上一个匹配项" @click="runSearch('prev')">↑</button>
                <button class="link" type="button" aria-label="下一个匹配项" @click="runSearch('next')">↓</button>
                <button class="link" type="button" aria-label="关闭搜索" @click="closeSearch">✕</button>
              </form>

              <div
                v-for="tab in tabs"
                :key="tab.id"
                v-show="tab.id === activeTabId"
                :ref="(el) => setTabMountRef(tab, el)"
                class="terminal-mount"
              />
            </div>

            <ShellSftpPanel
              v-if="sidePanel === 'sftp'"
              :connected="activeTab?.state === 'connected'"
              :api="activeTab?.sftpApi ?? null"
              @insert-path="insertPathIntoTerminal"
              @close="sidePanel = 'none'"
            />
            <ShellSnippetsDrawer
              v-else-if="sidePanel === 'snippets'"
              :connected="activeTab?.state === 'connected'"
              @run="runSnippetInTerminal"
              @close="sidePanel = 'none'"
            />
          </div>

          <dialog ref="pasteDialog" class="paste-confirm" aria-labelledby="paste-heading" @cancel.prevent="finishPaste()">
            <h3 id="paste-heading">粘贴到 {{ activeTab?.target }}？</h3>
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
.host-filter { margin-block: 0.5rem; width: 100%; }
.paste-confirm {
  margin: auto; width: min(32rem, 92vw); padding: 1.2rem; overflow-wrap: anywhere;
  border: 1px solid var(--color-border); border-radius: var(--radius-lg);
  background: var(--color-surface-elevated); color: var(--color-text);
}
.paste-confirm::backdrop { background: rgb(0 0 0 / 0.55); }
.paste-confirm pre { max-height: 38dvh; overflow: auto; padding: 0.75rem; white-space: pre-wrap; background: var(--color-input); }
.paste-confirm p, .paste-confirm pre { margin-block: 0.8rem; font-size: 0.875rem; }
.paste-confirm button + button { margin-left: 0.6rem; }

.head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  margin-bottom: 1rem;
}
.head__left {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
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
.head__status.is-connecting .head__dot { background: var(--color-warn); }
.head__status.is-connected { border-color: rgba(34, 197, 94, 0.35); color: var(--color-text); }
.head__status.is-connected .head__dot { background: #22c55e; }
.rtt-badge { font-size: 0.7rem; padding-left: 0.3rem; border-left: 1px solid var(--color-border-soft); }
.rtt-ok { color: var(--color-ok); }
.rtt-warn { color: var(--color-warn); }
.rtt-bad { color: var(--color-danger); }

.workspace {
  display: grid;
  grid-template-columns: 15.5rem minmax(0, 1fr);
  gap: var(--space-4);
  align-items: start;
}
.workspace.is-collapsed {
  grid-template-columns: minmax(0, 1fr);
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
  margin-bottom: 0.6rem;
}
.hosts__title { margin: 0; font-size: var(--text-sm); font-weight: 600; }
.hosts__empty { margin: 0; font-size: var(--text-xs); line-height: 1.6; color: var(--color-text-dim); }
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
}
.host-card:hover { border-color: var(--color-border-strong); }
.host-card.is-active { border-color: var(--color-accent-border); background: var(--color-accent-soft); }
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
.host-card__tag { font-size: 0.68rem; color: var(--color-text-dim); }
.host-card__ops {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 0.25rem;
  flex-shrink: 0;
}
.host-card__go { font-size: 0.72rem; font-weight: 600; color: var(--color-accent); }
.host-card__del { font-size: 0.72rem; }

.main {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
  min-width: 0;
}
.connect-card {
  padding: var(--space-4);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  background: var(--color-surface);
  box-shadow: var(--shadow-card);
}
.connect-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(10rem, 1fr));
  gap: 0.65rem;
}
.host-groups {
  display: flex;
  flex-wrap: wrap;
  gap: 0.3rem;
  margin-bottom: 0.5rem;
}
.host-group-chip {
  padding: 0.15rem 0.5rem;
  border-radius: 999px;
  border: 1px solid var(--color-border-soft);
  background: transparent;
  color: var(--color-text-muted);
  font-size: 0.7rem;
  cursor: pointer;
}
.host-group-chip.is-active {
  border-color: var(--color-accent-border);
  background: var(--color-accent-soft);
  color: var(--color-accent);
}
.theme-chip.is-broadcast {
  border-color: rgba(245, 158, 11, 0.7);
  background: rgba(245, 158, 11, 0.22);
  color: #fbbf24;
  font-weight: 600;
}
.field { display: flex; flex-direction: column; gap: 0.28rem; }
.field__label { font-size: var(--text-xs); color: var(--color-text-muted); }
.field__label em { font-style: normal; color: var(--color-accent); }
.field__input {
  width: 100%;
  padding: 0.42rem 0.65rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-input);
  color: var(--color-text);
  font-size: var(--text-sm);
}
.field__input:focus { outline: none; border-color: var(--color-accent-border); }
.connect-secret { margin-top: 0.65rem; }
.connect-secret--key { display: grid; grid-template-columns: 1fr; gap: 0.55rem; }
.connect-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.55rem;
  margin-top: 0.75rem;
}
.lan-guide--inline {
  margin-top: 0.7rem;
  padding-top: 0.6rem;
  border-top: 1px solid var(--color-border-soft);
  font-size: var(--text-xs);
  color: var(--color-text-muted);
}
.lan-guide__summary { cursor: pointer; user-select: none; color: var(--color-text-secondary); }
.lan-guide__body p { margin: 0.45rem 0; }
.lan-guide__cmd {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  padding: 0.35rem 0.6rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-xs);
  background: var(--color-input);
}

/* 终端舞台 */
.terminal-stage {
  display: flex;
  flex-direction: column;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow-card);
  overflow: hidden;
}
.terminal-stage.is-fullscreen {
  position: fixed;
  inset: 0;
  z-index: var(--z-modal, 80);
  border-radius: 0;
  border: 0;
}

.tab-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  padding: 0.35rem 0.6rem 0;
  border-bottom: 1px solid rgba(255, 255, 255, 0.08);
}
.tab-list {
  display: flex;
  align-items: center;
  gap: 0.3rem;
  overflow-x: auto;
  min-width: 0;
}
.tab-item {
  display: inline-flex;
  align-items: center;
  border: 1px solid transparent;
  border-bottom: none;
  border-radius: var(--radius-xs) var(--radius-xs) 0 0;
  background: rgba(255, 255, 255, 0.03);
  color: var(--color-text-muted);
}
.tab-item.is-active {
  border-color: rgba(255, 255, 255, 0.14);
  background: rgba(255, 255, 255, 0.09);
  color: var(--color-text);
}
.tab-item__btn {
  display: inline-flex;
  align-items: center;
  gap: 0.4rem;
  padding: 0.32rem 0.55rem 0.32rem 0.65rem;
  border: 0;
  background: transparent;
  color: inherit;
  font-size: 0.74rem;
  cursor: pointer;
  white-space: nowrap;
}
.tab-item__label {
  max-width: 10rem;
  overflow: hidden;
  text-overflow: ellipsis;
}
.tab-dot {
  width: 0.42rem;
  height: 0.42rem;
  border-radius: 50%;
  background: var(--color-text-dim);
}
.tab-dot.is-connecting { background: var(--color-warn); }
.tab-dot.is-connected { background: #22c55e; }
.tab-item__btn, .tab-item__close, .tab-add {
  min-width: var(--tap-size, 2rem);
  min-height: var(--tap-size, 2rem);
}
.tab-item__close {
  border: 0;
  background: transparent;
  color: var(--color-text-dim);
  padding: 0.25rem;
  font-size: 0.85rem;
  line-height: 1;
  cursor: pointer;
}
.tab-item__close:hover { color: var(--color-danger); }
.tab-add {
  border: 0;
  background: transparent;
  color: var(--color-text-muted);
  padding: 0.28rem 0.55rem;
  font-size: 0.9rem;
  cursor: pointer;
}
.tab-add:hover:not(:disabled) { color: var(--color-accent); }
.tab-add:disabled { opacity: 0.35; cursor: not-allowed; }
.tab-meta {
  display: inline-flex;
  align-items: center;
  gap: 0.5rem;
  font-size: 0.7rem;
  color: var(--color-text-muted);
  padding-bottom: 0.25rem;
  white-space: nowrap;
}

.terminal-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.4rem 0.7rem;
  padding: 0.4rem 0.75rem;
  border-bottom: 1px solid rgba(255, 255, 255, 0.08);
  font-size: var(--text-xs);
}
.terminal-bar__title {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 24rem;
}
.terminal-bar__actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.3rem;
}
.terminal-bar__sep {
  width: 1px;
  height: 0.85rem;
  margin: 0 0.2rem;
  background: var(--color-border);
}
.is-panel-on {
  color: var(--color-accent);
  font-weight: 600;
}

.terminal-body {
  display: flex;
  min-width: 0;
  height: 31rem;
  position: relative;
}
.terminal-stage.is-expanded .terminal-body {
  height: calc(100vh - 13.5rem);
  min-height: 28rem;
}
.terminal-stage.is-fullscreen .terminal-body {
  flex: 1;
  height: auto;
}
.terminal-pane {
  position: relative;
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
}
.terminal-mount {
  flex: 1;
  width: 100%;
  height: 100%;
  padding: 0.45rem 0.6rem;
  overflow: hidden;
}

.search-bar {
  position: absolute;
  top: 0.5rem;
  right: 0.75rem;
  z-index: 10;
  display: flex;
  align-items: center;
  gap: 0.4rem;
  padding: 0.32rem 0.55rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-surface-elevated);
  box-shadow: var(--shadow-popover);
  font-size: 0.72rem;
}
.search-bar__input {
  width: 11rem;
  padding: 0.22rem 0.45rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-xs);
  background: var(--color-input);
  color: var(--color-text);
  font-size: 0.74rem;
}
.search-opt {
  display: inline-flex;
  align-items: center;
  gap: 0.2rem;
  color: var(--color-text-muted);
  cursor: pointer;
}

.theme-dropdown { position: relative; }
.theme-trigger {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  padding: 0.2rem 0.5rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-xs);
  background: rgba(255, 255, 255, 0.05);
  color: inherit;
  font-size: 0.72rem;
  cursor: pointer;
}
.theme-trigger__caret { font-size: 0.62rem; opacity: 0.7; }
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
  padding: 0.38rem 0.55rem;
  border: 0;
  border-radius: var(--radius-xs);
  background: transparent;
  color: var(--color-text-muted);
  font-size: var(--text-xs);
  text-align: left;
  cursor: pointer;
}
.theme-menu__item:hover { color: var(--color-text); background: var(--color-hover); }
.theme-menu__item.is-active { color: var(--color-accent); background: var(--color-accent-soft); font-weight: 600; }
.theme-menu__label { flex: 1; }
.theme-menu__check { font-size: 0.7rem; }
.theme-chip {
  display: inline-flex;
  align-items: center;
  padding: 0.16rem 0.45rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-pill);
  background: rgba(255, 255, 255, 0.04);
  color: inherit;
  font-size: 0.7rem;
  cursor: pointer;
}
.theme-chip.is-active {
  border-color: var(--color-accent);
  background: var(--color-accent-soft);
  color: var(--color-accent);
  font-weight: 600;
}
.theme-chip__dot {
  width: 0.48rem;
  height: 0.48rem;
  border-radius: 50%;
}

@media (max-width: 64rem) {
  .workspace { grid-template-columns: 1fr; }
  .terminal-stage .terminal-body,
  .terminal-stage.is-expanded .terminal-body {
    flex-direction: column;
    height: auto;
    min-height: 0;
  }
  .terminal-mount {
    height: 24rem;
    min-height: 20rem;
  }
}
</style>
