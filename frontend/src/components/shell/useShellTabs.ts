import { computed, nextTick, onScopeDispose, ref, shallowReactive, watch, type Ref } from 'vue'
import { useDialog } from '../../composables/useDialog'
import { useToast } from '../../composables/useToast'
import type { useShellPreferences } from '../../composables/useShellPreferences'
import { createShellConnection, type ShellTab, type EventLevel } from './shellConnection'
import { createShellTerminal } from './shellTerminal'

export const MAX_TABS = 5
const encoder = new TextEncoder()

interface TabHooks {
  record: (tab: ShellTab, message: string, level?: EventLevel) => void
  fingerprint: (hostId: number, fingerprint: string) => void
  paste: () => void
  search: () => void
  closed: (socket: WebSocket) => void
}

export function useShellTabs(
  prefs: ReturnType<typeof useShellPreferences>,
  configOpen: Ref<boolean>,
  hooks: TabHooks,
) {
  const toast = useToast()
  const dialog = useDialog()
  const tabs = shallowReactive<ShellTab[]>([])
  const runtimes = new Map<number, ReturnType<typeof createRuntime>>()
  const activeTabId = ref<number | null>(null)
  const activeTab = computed(() => tabs.find(t => t.id === activeTabId.value) ?? null)
  const connectedTabCount = computed(() => tabs.filter(t => t.state === 'connected').length)
  const anyActiveSession = computed(() => tabs.some(t => t.state !== 'idle'))
  const broadcastMode = ref(false)
  let nextId = 1

  watch(connectedTabCount, (count) => {
    if (count < 2) broadcastMode.value = false
  }, { flush: 'sync' })

  function getRuntime(id: number) {
    return runtimes.get(id)
  }

  function sendTextToTargetTabs(text: string, origin = activeTabId.value) {
    if (origin === null) return
    const encoded = encoder.encode(text)
    // 后台标签可能产生终端协议响应，只允许回到发起请求的连接。
    const broadcast = origin === activeTabId.value && broadcastMode.value && connectedTabCount.value >= 2
    for (const tab of tabs) {
      if (tab.state !== 'connected' || (!broadcast && tab.id !== origin)) continue
      const socket = getRuntime(tab.id)?.ws
      if (socket?.readyState === WebSocket.OPEN) socket.send(encoded)
    }
  }

  function createRuntime(id: number, label: string) {
    const isActive = () => activeTabId.value === id
    const terminal = createShellTerminal(prefs, {
      isActive,
      resize: (cols, rows) => connection.resize(cols, rows),
      input: text => sendTextToTargetTabs(text, id),
      paste: hooks.paste,
      search: hooks.search,
    })
    const connection = createShellConnection(id, label, {
      async prepare(retry) {
        await nextTick()
        terminal.syncSize()
        if (!retry) terminal.term?.reset()
        return { cols: terminal.term?.cols ?? 100, rows: terminal.term?.rows ?? 30 }
      },
      ready(retry) {
        if (isActive() && !retry) configOpen.value = false
        terminal.term?.clear()
        void nextTick(() => {
          terminal.syncSize()
          if (isActive()) terminal.term?.focus()
        })
      },
      closed: hooks.closed,
      fingerprint: hooks.fingerprint,
      autoColor: () => prefs.autoColorShell.value,
      autoReconnect: () => prefs.autoReconnect.value,
      record: (message, level) => hooks.record(connection.tab, message, level),
      write: data => terminal.term?.write(data),
    })
    return {
      connection,
      get ws() { return connection.socket },
      get term() { return terminal.term },
      mount: terminal.mount,
      setWebgl: terminal.setWebgl,
      syncSize: terminal.syncSize,
      searchAddon: terminal.search,
      dispose() {
        connection.dispose()
        terminal.dispose()
      },
    }
  }

  function createTab(label: string) {
    const id = nextId++
    const rt = createRuntime(id, label)
    const { tab } = rt.connection
    runtimes.set(id, rt)
    hooks.record(tab, '打开终端标签')
    tabs.push(tab)
    activeTabId.value = id
    return tab
  }

  function selectTab(id: number) {
    activeTabId.value = id
    void nextTick(() => {
      const rt = getRuntime(id)
      rt?.syncSize()
      if (activeTabId.value === id) rt?.term?.focus()
    })
  }

  function addNewTab() {
    if (tabs.length >= MAX_TABS) {
      toast.error(`最多同时打开 ${MAX_TABS} 个终端标签`)
      return
    }
    createTab(`终端 ${tabs.length + 1}`)
    configOpen.value = true
  }

  async function closeTab(id: number) {
    const rt = getRuntime(id)
    if (!rt) return
    const { tab } = rt.connection
    if (tab.state !== 'idle' && !await dialog.confirm({
      title: `关闭终端「${tab.label}」？`,
      message: '当前 SSH 会话仍在运行，关闭将断开连接。',
      tone: 'danger',
      confirmText: '断开并关闭',
    })) return
    const idx = tabs.indexOf(tab)
    if (idx === -1 || !runtimes.has(id)) return
    hooks.record(tab, '关闭终端标签')
    rt.dispose()
    runtimes.delete(id)
    tabs.splice(idx, 1)
    if (!tabs.length) {
      createTab('终端 1')
      configOpen.value = false
    } else if (activeTabId.value === id) {
      selectTab(tabs[Math.max(0, idx - 1)]!.id)
    }
  }

  onScopeDispose(() => {
    for (const rt of runtimes.values()) rt.dispose()
    runtimes.clear()
  })

  return {
    tabs, activeTabId, activeTab, connectedTabCount, anyActiveSession, broadcastMode,
    getRuntime, createTab, selectTab, addNewTab, closeTab, sendTextToTargetTabs,
    setTabMountRef: (tab: ShellTab, el: unknown) => getRuntime(tab.id)?.mount(el),
    disconnectTab: (tab: ShellTab) => getRuntime(tab.id)?.connection.disconnect(),
    syncTabSize: (tab: ShellTab) => getRuntime(tab.id)?.syncSize(),
  }
}
