import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { issueSshTicket } from '../../api/shell'
import { createShellConnection, type ConnectSnapshot } from './shellConnection'

vi.mock('../../api/shell', () => ({
  issueSshTicket: vi.fn(),
  shellWsUrl: () => 'wss://example.test/shell',
}))

const snapshot: ConnectSnapshot = {
  host_id: 1, label: '主机', host: 'example.test', username: 'test',
  auth_type: 'password', port: 22, password: 'mock-password',
}
const ticket = { ticket: 'mock-ticket', ws_path: '/shell', expires_in: 60 }

class FakeSocket {
  static OPEN = 1
  static CONNECTING = 0
  readyState = 1
  send = vi.fn()
  close = vi.fn()
  onopen?: () => void
  onmessage?: (e: { data: string | ArrayBuffer }) => void
  onclose?: (e: { code: number }) => void
  message(data: unknown) { this.onmessage?.({ data: JSON.stringify(data) }) }
}

function setup() {
  const hooks = {
    prepare: async () => ({ cols: 80, rows: 25 }),
    write: vi.fn(), record: vi.fn(), ready: vi.fn(), closed: vi.fn(), fingerprint: vi.fn(),
    autoColor: () => true, autoReconnect: () => true,
  }
  const connection = createShellConnection(1, '终端', hooks)
  const socket = () => connection.socket as unknown as FakeSocket
  return { hooks, connection, socket, tab: connection.tab }
}

beforeEach(() => {
  vi.useFakeTimers()
  vi.stubGlobal('WebSocket', FakeSocket)
  vi.mocked(issueSshTicket).mockResolvedValue(ticket)
})
afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
  vi.resetAllMocks()
})

it('标签在等待 DOM 时关闭，不申请票据或创建孤立连接', async () => {
  const { connection } = setup()
  const first = connection.connect(snapshot)
  connection.dispose()
  await first
  await connection.connect(snapshot)
  expect(issueSshTicket).not.toHaveBeenCalled()
  expect(connection.socket).toBeNull()
  expect(vi.getTimerCount()).toBe(0)
})

it('过期票据不会覆盖后来建立的连接，凭据不保存在标签状态中', async () => {
  const { connection, tab, socket } = setup()
  let resolve!: (result: typeof ticket) => void
  vi.mocked(issueSshTicket).mockImplementationOnce(() => new Promise(done => { resolve = done }))
  const slow = connection.connect(snapshot)
  await Promise.resolve()
  const signal = vi.mocked(issueSshTicket).mock.calls[0][1]
  expect(signal?.aborted).toBe(false)
  connection.disconnect()
  expect(signal?.aborted).toBe(true)
  await connection.connect(snapshot)
  const current = socket()
  current.onopen?.()
  current.message({ type: 'ready' })
  resolve(ticket)
  await slow
  expect(socket()).toBe(current)
  expect(tab.state).toBe('connected')
  expect(JSON.stringify(tab)).not.toContain('mock-')
  connection.dispose()
  expect(vi.getTimerCount()).toBe(0)
})

it('连接超时会关闭套接字，忽略随后到达的 ready', async () => {
  const { connection, socket, tab } = setup()
  await connection.connect(snapshot)
  const late = socket().onmessage
  vi.advanceTimersByTime(30_000)
  late?.({ data: '{"type":"ready"}' })
  expect(tab.state).toBe('idle')
  expect(tab.error).toContain('连接超时')
  expect(vi.getTimerCount()).toBe(0)
})

it('网关就绪后启动心跳和计时，断开会释放彩显、传输及重试', async () => {
  const { connection, tab, socket, hooks } = setup()
  await connection.connect(snapshot)
  const ws = socket()
  ws.onopen?.()
  expect(JSON.parse(ws.send.mock.calls[0][0])).toEqual({ type: 'auth', ticket: ticket.ticket })
  ws.message({ type: 'ready', is_new_fingerprint: true, host_id: 1, fingerprint: 'fp' })
  expect(hooks.fingerprint).toHaveBeenCalledWith(1, 'fp')
  vi.advanceTimersByTime(15_000)
  expect(tab.elapsed).toBe(15)
  ws.message({ type: 'pong', ts: Date.now() - 78 })
  expect(tab.rttMs).toBe(78)
  const pending = tab.sftpApi!.list('.')
  ws.onmessage?.({ data: new ArrayBuffer(2) })
  ws.onclose?.({ code: 1006 })
  await expect(pending).rejects.toThrow('连接已断开')
  expect(tab.sftpApi).toBeNull()
  expect(vi.getTimerCount()).toBe(1)
  connection.dispose()
  expect(vi.getTimerCount()).toBe(0)
  vi.advanceTimersByTime(20_000)
  expect(issueSshTicket).toHaveBeenCalledTimes(1)
})

it('意外断线按 2、4、8 秒退避，失败三次后终止', async () => {
  const { connection, socket } = setup()
  await connection.connect(snapshot)
  socket().message({ type: 'ready' })
  for (const delay of [2, 4, 8]) {
    socket().onclose?.({ code: 1006 })
    await vi.advanceTimersByTimeAsync(delay * 1000 - 1)
    expect(connection.socket).toBeNull()
    await vi.advanceTimersByTimeAsync(1)
    expect(connection.socket).toBeTruthy()
  }
  socket().onclose?.({ code: 1006 })
  expect(vi.getTimerCount()).toBe(0)
  expect(issueSshTicket).toHaveBeenCalledTimes(4)
})
