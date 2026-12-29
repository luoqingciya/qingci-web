import { effectScope, ref } from 'vue'
import { afterEach, expect, it, vi } from 'vitest'
import { useShellPreferences } from '../../composables/useShellPreferences'
import { useShellTabs } from './useShellTabs'
import { createShellTerminal } from './shellTerminal'

vi.mock('./shellTerminal', () => ({
  createShellTerminal: vi.fn(() => ({ syncSize: vi.fn(), dispose: vi.fn() })),
}))
vi.mock('../../api/shell', () => ({
  issueSshTicket: async () => ({ ticket: 'mock', ws_path: '/shell' }),
  shellWsUrl: () => 'wss://example.test/shell',
}))

class Socket {
  static OPEN = 1
  readyState = 1
  send = vi.fn()
  close = vi.fn()
  onmessage?: (event: { data: string }) => void
}

afterEach(() => {
  vi.unstubAllGlobals()
  vi.clearAllMocks()
  vi.useRealTimers()
})

it('多标签输入遵循来源与广播偏好，关闭和卸载各自释放一次', async () => {
  vi.useFakeTimers()
  vi.stubGlobal('window', { innerWidth: 1024 })
  vi.stubGlobal('WebSocket', Socket)
  const scope = effectScope()
  const ui = scope.run(() => useShellTabs(useShellPreferences(), ref(false), {
    record: vi.fn(), closed: vi.fn(), paste: vi.fn(), search: vi.fn(), fingerprint: vi.fn(),
  }))!
  async function add(label: string) {
    const tab = ui.createTab(label)
    const rt = ui.getRuntime(tab.id)!
    await rt.connection.connect({
      label, host_id: null, host: 'example.test', username: 'test', port: 22, auth_type: 'key',
    })
    const ws = rt.ws as unknown as Socket
    ws.onmessage?.({ data: '{"type":"ready"}' })
    return { tab, ws, input: vi.mocked(createShellTerminal).mock.calls.at(-1)![1].input }
  }
  const a = await add('A')
  const b = await add('B')
  expect(ui.activeTab.value).toBe(b.tab)
  expect(ui.connectedTabCount.value).toBe(2)
  a.ws.send.mockClear()
  b.ws.send.mockClear()
  b.input('first')
  expect(a.ws.send).not.toHaveBeenCalled()
  expect(b.ws.send).toHaveBeenCalledTimes(1)
  ui.broadcastMode.value = true
  b.input('second')
  expect(a.ws.send).toHaveBeenCalledTimes(1)
  expect(b.ws.send).toHaveBeenCalledTimes(2)
  a.input('protocol response')
  expect(a.ws.send).toHaveBeenCalledTimes(2)
  expect(b.ws.send).toHaveBeenCalledTimes(2)
  ui.disconnectTab(b.tab)
  expect(ui.broadcastMode.value).toBe(false)
  await ui.closeTab(b.tab.id)
  expect(ui.activeTab.value).toBe(a.tab)
  scope.stop()
  expect(a.ws.close).toHaveBeenCalledTimes(1)
  expect(b.ws.close).toHaveBeenCalledTimes(1)
  expect(vi.getTimerCount()).toBe(0)
  for (const terminal of vi.mocked(createShellTerminal).mock.results) {
    expect(terminal.value.dispose).toHaveBeenCalledTimes(1)
  }
})
