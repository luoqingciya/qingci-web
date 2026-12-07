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
import { computed, nextTick, onMounted, onUnmounted, reactive, ref } from 'vue'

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
import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
import { useToast } from '../../composables/useToast'

type ConnState = 'idle' | 'connecting' | 'connected'

const dialog = useDialog()
const toast = useToast()

const hosts = ref<SshHost[]>([])
const loadingHosts = ref(true)
const savingHost = ref(false)
const selectedHostId = ref<number | null>(null)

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

const savedThemeId = window.localStorage.getItem(THEME_STORAGE_KEY)
const activeThemeId = ref(
  TERMINAL_THEMES.some((t) => t.id === savedThemeId) ? (savedThemeId as string) : 'dracula',
)
const savedFontSize = Number(window.localStorage.getItem(FONT_SIZE_STORAGE_KEY))
const fontSize = ref(
  Number.isFinite(savedFontSize) && savedFontSize >= 12 && savedFontSize <= 20 ? savedFontSize : 14,
)

const activePreset = computed(
  () => TERMINAL_THEMES.find((t) => t.id === activeThemeId.value) ?? TERMINAL_THEMES[0]!,
)

function selectTheme(id: string): void {
  activeThemeId.value = id
  window.localStorage.setItem(THEME_STORAGE_KEY, id)
  if (term) {
    term.options.theme = activePreset.value.theme
  }
}

function adjustFontSize(delta: number): void {
  const next = Math.min(20, Math.max(12, fontSize.value + delta))
  if (next === fontSize.value) return
  fontSize.value = next
  window.localStorage.setItem(FONT_SIZE_STORAGE_KEY, String(next))
  if (term) {
    term.options.fontSize = next
    syncTerminalSize()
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

const selectedHost = computed(
  () => hosts.value.find((h) => h.id === selectedHostId.value) ?? null,
)

/** 可选跳板机：须为已保存凭据的直连主机，且不能选自己 */
const jumpCandidates = computed(() =>
  hosts.value.filter(
    (h) => h.id !== selectedHostId.value && h.jump_host_id === null && h.has_secret,
  ),
)

function hostNameById(id: number | null): string {
  if (id === null) return ''
  return hosts.value.find((h) => h.id === id)?.name ?? `#${id}`
}

const statusLabel = computed(() => {
  if (connState.value === 'connected') return `已连接 · ${connTarget.value}`
  if (connState.value === 'connecting') return '连接中…'
  return '未连接'
})

async function loadHosts(): Promise<void> {
  loadingHosts.value = true
  try {
    hosts.value = await fetchSshHosts()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '加载主机列表失败')
  } finally {
    loadingHosts.value = false
  }
}

function selectHost(item: SshHost): void {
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
}

function resetForm(): void {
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
}

async function saveBookmark(): Promise<void> {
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
      await loadHosts()
      selectHost(updated)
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
      await loadHosts()
      selectHost(created)
      toast.success('已保存为常用主机')
    }
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '保存失败')
  } finally {
    savingHost.value = false
  }
}

async function removeBookmark(item: SshHost): Promise<void> {
  const confirmed = await dialog.confirm({
    title: `删除主机「${item.name}」？`,
    message: '仅删除后台保存的连接配置，不影响远程服务器。',
    tone: 'danger',
    confirmText: '删除',
  })
  if (!confirmed) return
  try {
    await deleteSshHost(item.id)
    if (selectedHostId.value === item.id) resetForm()
    await loadHosts()
    toast.success('已删除主机')
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '删除失败')
  }
}

async function resetFingerprint(): Promise<void> {
  const target = selectedHost.value
  if (!target?.host_key_fingerprint) return
  const confirmed = await dialog.confirm({
    title: `重置「${target.name}」的主机指纹？`,
    message: '仅在目标服务器重装系统或更换 SSH 主机密钥后操作，下次连接将重新记录指纹。',
    tone: 'danger',
    confirmText: '重置指纹',
  })
  if (!confirmed) return
  try {
    const updated = await clearSshFingerprint(target.id)
    await loadHosts()
    selectHost(updated)
    toast.success('已清除主机指纹')
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '重置失败')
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
  term.writeln('\x1b[90mWebSSH 终端就绪。请在上方填写主机信息或从左侧选择常用主机后点击「连接」。\x1b[0m')

  term.onData((data) => {
    if (connState.value === 'connected' && ws && ws.readyState === WebSocket.OPEN) {
      ws.send(utf8Encoder.encode(data))
    }
  })

  resizeObserver = new ResizeObserver(() => {
    syncTerminalSize()
  })
  resizeObserver.observe(termMountRef.value)
}

function cleanupSocket(): void {
  if (pingTimer !== undefined) {
    window.clearInterval(pingTimer)
    pingTimer = undefined
  }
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
  const port = Number(form.port) || 22
  if (!host || !username) {
    connError.value = '请填写主机地址和用户名'
    return
  }

  connError.value = null
  disconnect('重新建立连接')
  initTerminal()
  syncTerminalSize()

  connState.value = 'connecting'
  connTarget.value = `${username}@${host}:${port}`
  connFingerprint.value = ''
  term?.reset()
  term?.writeln(`\x1b[90m正在向网关申请一次性加密票据并连接 ${connTarget.value} …\x1b[0m`)

  let ticketRes: { ticket: string; ws_path: string }
  try {
    ticketRes = await issueSshTicket({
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
  } catch (err) {
    connState.value = 'idle'
    connTarget.value = ''
    const msg = err instanceof Error ? err.message : '申请连接票据失败'
    connError.value = msg
    term?.writeln(`\r\n\x1b[31m[错误] ${msg}\x1b[0m`)
    return
  }

  const socket = new WebSocket(shellWsUrl(ticketRes.ws_path))
  socket.binaryType = 'arraybuffer'
  ws = socket

  socket.onopen = () => {
    socket.send(JSON.stringify({ type: 'auth', ticket: ticketRes.ticket }))
    pingTimer = window.setInterval(() => {
      sendWs({ type: 'ping' })
    }, 25_000)
  }

  socket.onmessage = (event) => {
    if (event.data instanceof ArrayBuffer) {
      term?.write(new Uint8Array(event.data))
      return
    }
    let msg: Record<string, unknown>
    try {
      msg = JSON.parse(String(event.data)) as Record<string, unknown>
    } catch {
      return
    }
    const type = msg.type
    if (type === 'ready') {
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
          .then(() => loadHosts())
          .catch(() => {})
      }
    } else if (type === 'error' && typeof msg.message === 'string') {
      connError.value = msg.message
      term?.writeln(`\r\n\x1b[31m[错误] ${msg.message}\x1b[0m`)
    } else if (type === 'closed') {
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

onMounted(async () => {
  setPageMeta({ title: '远程终端' })
  initTerminal()
  document.addEventListener('fullscreenchange', onFullscreenChange)
  await loadHosts()
})

onUnmounted(() => {
  document.removeEventListener('fullscreenchange', onFullscreenChange)
  cleanupSocket()
  resizeObserver?.disconnect()
  resizeObserver = null
  term?.dispose()
  term = null
  fitAddon = null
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
      <aside class="hosts" aria-label="常用主机">
        <div class="hosts__head">
          <h2 class="hosts__title">常用主机</h2>
          <button class="link" type="button" @click="resetForm">＋ 新建</button>
        </div>

        <p v-if="loadingHosts" class="hosts__empty">加载中…</p>
        <p v-else-if="!hosts.length" class="hosts__empty">
          还没有保存的主机，可在右侧填写后保存为常用主机。
        </p>

        <ul v-else class="hosts__list">
          <li
            v-for="item in hosts"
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
              @click="removeBookmark(item)"
            >
              删
            </button>
          </li>
        </ul>
      </aside>

      <!-- 右侧：连接表单 + 终端画布 -->
      <div class="main">
        <form class="connect-card" @submit.prevent="connect">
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
            <label class="field">
              <span class="field__label">认证方式</span>
              <select v-model="form.auth_type" class="field__input">
                <option value="password">密码认证</option>
                <option value="key">SSH 私钥</option>
              </select>
            </label>
            <label class="field">
              <span class="field__label">SSH 跳板机（ProxyJump）</span>
              <select v-model="form.jump_host_id" class="field__input">
                <option :value="null">直连（不使用跳板机）</option>
                <option v-for="jh in jumpCandidates" :key="jh.id" :value="jh.id">
                  经由 {{ jh.name }}（{{ jh.host }}）
                </option>
              </select>
            </label>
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
              断开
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
              @click="resetFingerprint"
            >
              重置指纹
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
              <div class="theme-picker" role="group" aria-label="终端配色方案">
                <button
                  v-for="preset in TERMINAL_THEMES"
                  :key="preset.id"
                  class="theme-chip"
                  :class="{ 'is-active': activeThemeId === preset.id }"
                  type="button"
                  :title="preset.label"
                  @click="selectTheme(preset.id)"
                >
                  <span
                    class="theme-chip__dot"
                    :style="{ background: preset.swatch }"
                    aria-hidden="true"
                  />
                  <span>{{ preset.label }}</span>
                </button>
              </div>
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
              <button class="link" type="button" @click="clearScreen">清屏</button>
              <button class="link" type="button" @click="toggleFullscreen">
                {{ isFullscreen ? '退出全屏' : '全屏' }}
              </button>
            </div>
          </div>
          <div ref="termMountRef" class="terminal-mount" />
        </section>
      </div>
    </div>
  </ContentPage>
</template>

<style scoped>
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
  overflow: hidden;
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

.theme-picker {
  display: inline-flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.25rem;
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
