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
import { Terminal } from '@xterm/xterm'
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
})

const connState = ref<ConnState>('idle')
const connTarget = ref('')
const connFingerprint = ref('')
const connError = ref<string | null>(null)
const isFullscreen = ref(false)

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
    fontSize: 14,
    lineHeight: 1.35,
    scrollback: 5000,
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

        <!-- 终端舞台 -->
        <section
          ref="termStageRef"
          class="terminal-stage"
          :class="{ 'is-fullscreen': isFullscreen }"
          aria-label="SSH 终端窗口"
        >
          <div class="terminal-bar">
            <span class="terminal-bar__title mono">
              {{ connTarget || '未连接' }}
              <template v-if="connFingerprint"> · {{ connFingerprint }}</template>
            </span>
            <div class="terminal-bar__actions">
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
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  padding: 0.5rem 0.85rem;
  border-bottom: 1px solid var(--color-border-soft);
  background: #111114;
  font-size: var(--text-xs);
  color: var(--color-text-muted);
}

.terminal-bar__actions {
  display: flex;
  align-items: center;
  gap: 0.75rem;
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
