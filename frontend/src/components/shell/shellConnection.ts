import { reactive } from 'vue'
import { issueSshTicket, shellWsUrl, type SshAuthType } from '../../api/shell'
import { createSftpClient, type SftpClientApi } from './sftpClient'
import { SHELL_COLOR_INIT_CMD } from './shellColors'

export interface ConnectSnapshot {
  host_id: number | null
  host: string
  port: number
  username: string
  auth_type: SshAuthType
  password?: string
  private_key?: string
  passphrase?: string
  label: string
}

export type EventLevel = 'info' | 'warning' | 'error'

interface ConnectionHooks {
  prepare: (retry: boolean) => Promise<{ cols: number; rows: number }>
  write: (data: Uint8Array | string) => void
  record: (message: string, level?: EventLevel) => void
  ready: (retry: boolean) => void
  fingerprint: (hostId: number, fingerprint: string) => void
  closed: (socket: WebSocket) => void
  autoReconnect: () => boolean
  autoColor: () => boolean
}

export interface ShellTab {
  id: number
  label: string
  state: 'idle' | 'connecting' | 'connected'
  target: string
  fingerprint: string
  error: string | null
  elapsed: number
  rttMs: number | null
  hasTarget: boolean
  sftpApi: SftpClientApi | null
}

const MAX_RECONNECT = 3
const utf8 = new TextEncoder()

/** 标签只暴露可展示的状态。票据、重连凭据和底层连接留在该标签的闭包内。 */
export function createShellConnection(id: number, label: string, hooks: ConnectionHooks) {
  const tab = reactive<ShellTab>({
    id, label, state: 'idle', target: '', fingerprint: '', error: null,
    elapsed: 0, rttMs: null, hasTarget: false, sftpApi: null,
  })
  let generation = 0
  let disposed = false
  let lastConnect: ConnectSnapshot | null = null
  let ws: WebSocket | null = null
  let sftp: ReturnType<typeof createSftpClient> | undefined
  let retries = 0
  let ticketRequest: AbortController | undefined
  let reconnectTimer: ReturnType<typeof setTimeout> | undefined
  let connectTimer: ReturnType<typeof setTimeout> | undefined
  let colorTimer: ReturnType<typeof setTimeout> | undefined
  let sessionTimer: ReturnType<typeof setInterval> | undefined
  let pingTimer: ReturnType<typeof setInterval> | undefined

  function send(payload: Record<string, unknown>) {
    if (ws?.readyState === WebSocket.OPEN) ws.send(JSON.stringify(payload))
  }

  function release() {
    generation++
    ticketRequest?.abort()
    ticketRequest = undefined
    clearTimeout(connectTimer)
    clearTimeout(colorTimer)
    clearTimeout(reconnectTimer)
    clearInterval(sessionTimer)
    clearInterval(pingTimer)
    sftp?.close()
    sftp = undefined
    tab.sftpApi = null
    tab.state = 'idle'
    tab.target = ''
    tab.fingerprint = ''
    tab.elapsed = 0
    tab.rttMs = null
    const socket = ws
    if (!socket) return
    ws = null
    socket.onopen = socket.onmessage = socket.onerror = socket.onclose = null
    if (socket.readyState === WebSocket.OPEN || socket.readyState === WebSocket.CONNECTING) {
      socket.close(1000)
    }
    hooks.closed(socket)
  }

  function disconnect(notice = '已主动断开连接') {
    if (tab.state !== 'idle') {
      hooks.record('本地断开连接')
      hooks.write(`\r\n\x1b[33m[${notice}]\x1b[0m\r\n`)
    }
    release()
  }

  function scheduleRetry() {
    if (!hooks.autoReconnect() || !lastConnect || retries >= MAX_RECONNECT) return false
    const attempt = generation
    const delay = 2 ** ++retries
    hooks.write(`\x1b[90m将在 ${delay}s 后自动重连（${retries}/${MAX_RECONNECT}）…\x1b[0m\r\n`)
    hooks.record(delay + ' 秒后重连', 'warning')
    reconnectTimer = setTimeout(() => {
      if (attempt === generation && hooks.autoReconnect() && lastConnect) void connect(lastConnect, true)
    }, delay * 1000)
    return true
  }

  function handleReady(socket: WebSocket, msg: Record<string, unknown>, retry: boolean) {
    clearTimeout(connectTimer)
    retries = 0
    const started = Date.now()
    sessionTimer = setInterval(() => {
      tab.elapsed = Math.floor((Date.now() - started) / 1000)
    }, 1000)
    hooks.record('SSH 连接已建立')
    tab.state = 'connected'
    if (typeof msg.target === 'string') tab.target = msg.target
    if (typeof msg.fingerprint === 'string') tab.fingerprint = msg.fingerprint
    sftp = createSftpClient(socket)
    tab.sftpApi = sftp.api
    hooks.ready(retry)
    if (msg.is_new_fingerprint === true && typeof msg.host_id === 'number' && tab.fingerprint) {
      hooks.fingerprint(msg.host_id, tab.fingerprint)
    }
  }

  function receiveControl(socket: WebSocket, data: string, retry: boolean) {
    let msg: Record<string, unknown>
    try {
      msg = JSON.parse(data)
    } catch {
      return
    }
    if (!msg || typeof msg.type !== 'string') return
    if (msg.type.startsWith('sftp_')) {
      if (msg.type === 'sftp_error') hooks.record('SFTP 请求失败', 'warning')
      sftp?.receive(msg)
    } else if (msg.type === 'pong' && typeof msg.ts === 'number') {
      const rtt = Date.now() - msg.ts
      if (rtt >= 0 && rtt < 60_000) tab.rttMs = rtt
    } else if (msg.type === 'ready' && tab.state === 'connecting') {
      handleReady(socket, msg, retry)
    } else if (msg.type === 'error' && typeof msg.message === 'string') {
      hooks.record('网关报告 SSH 错误', 'error')
      tab.error = msg.message
      hooks.write(`\r\n\x1b[31m[错误] ${msg.message}\x1b[0m\r\n`)
    } else if (msg.type === 'closed') {
      hooks.record('远端已关闭会话')
      release()
      const reason = typeof msg.reason === 'string' ? msg.reason : '连接已关闭'
      hooks.write(`\r\n\x1b[33m[${reason}]\x1b[0m\r\n`)
    }
  }

  function attach(socket: WebSocket, ticket: string, retry: boolean) {
    socket.binaryType = 'arraybuffer'
    ws = socket
    let colorScheduled = false
    socket.onopen = () => {
      if (ws !== socket) return
      send({ type: 'auth', ticket })
      const ping = () => send({ type: 'ping', ts: Date.now() })
      ping()
      pingTimer = setInterval(ping, 15_000)
    }
    socket.onmessage = ({ data }) => {
      if (ws !== socket) return
      if (typeof data === 'string') {
        receiveControl(socket, data, retry)
      } else if (data instanceof ArrayBuffer) {
        hooks.write(new Uint8Array(data))
        if (hooks.autoColor() && !colorScheduled && tab.state === 'connected') {
          colorScheduled = true
          colorTimer = setTimeout(() => {
            if (ws === socket && socket.readyState === WebSocket.OPEN && hooks.autoColor()) {
              socket.send(utf8.encode(SHELL_COLOR_INIT_CMD))
            }
          }, 350)
        }
      }
    }
    socket.onerror = () => {
      if (ws !== socket) return
      hooks.record('网关连接失败', 'error')
      tab.error = 'WebSocket 网关连接失败，请确认 Rust 网关 (:8001) 已启动'
    }
    socket.onclose = ({ code }) => {
      if (ws !== socket) return
      hooks.record('连接关闭 · ' + code, code === 1000 ? 'info' : 'warning')
      const wasConnected = tab.state === 'connected'
      release()
      if (code === 4429) {
        tab.error = '并发 SSH 会话已达上限，请先关闭其他终端标签页'
      } else if (code !== 1000) {
        hooks.write(`\r\n\x1b[33m[连接异常断开 (code ${code})]\x1b[0m\r\n`)
        if ((wasConnected || retry) && scheduleRetry()) return
        tab.error ??= `连接异常断开（${code}），可点击「重连」恢复`
      }
    }
  }

  async function connect(snap: ConnectSnapshot, retry = false) {
    if (disposed || tab.state === 'connecting') return
    release()
    if (!retry) retries = 0
    const attempt = generation
    lastConnect = snap
    hooks.record(retry ? '自动重连 · 第 ' + retries + ' 次' : '开始连接')
    tab.hasTarget = true
    tab.state = 'connecting'
    tab.label = snap.label || `${snap.username}@${snap.host}`
    tab.error = null
    tab.target = `${snap.username}@${snap.host}:${snap.port}`
    connectTimer = setTimeout(() => {
      if (generation !== attempt || tab.state !== 'connecting') return
      hooks.record('等待连接超时', 'error')
      tab.error = '连接超时，请检查网络和主机状态后重试'
      disconnect('连接超时')
    }, 30_000)
    try {
      const size = await hooks.prepare(retry)
      if (generation !== attempt) return
      hooks.write(`\x1b[90m正在${retry ? '尝试自动重连' : '向网关申请一次性加密票据并连接'} ${tab.target} …\x1b[0m\r\n`)
      ticketRequest = new AbortController()
      const result = await issueSshTicket({
        host_id: snap.host_id,
        host: snap.host,
        port: snap.port,
        username: snap.username,
        auth_type: snap.auth_type,
        password: snap.auth_type === 'password' ? snap.password : undefined,
        private_key: snap.auth_type === 'key' ? snap.private_key : undefined,
        passphrase: snap.auth_type === 'key' ? snap.passphrase : undefined,
        ...size,
      }, ticketRequest.signal)
      if (generation !== attempt) return
      ticketRequest = undefined
      attach(new WebSocket(shellWsUrl(result.ws_path)), result.ticket, retry)
    } catch (error) {
      if (generation !== attempt) return
      release()
      tab.error = error instanceof Error ? error.message : '申请连接票据失败'
      hooks.record('申请连接票据失败', 'error')
      hooks.write(`\r\n\x1b[31m[错误] ${tab.error}\x1b[0m\r\n`)
    }
  }

  return {
    tab, connect, disconnect,
    get socket() { return ws },
    reconnect() { if (lastConnect) return connect(lastConnect) },
    resize(cols: number, rows: number) { if (tab.state === 'connected') send({ type: 'resize', cols, rows }) },
    dispose() {
      disposed = true
      lastConnect = null
      release()
    },
  }
}
