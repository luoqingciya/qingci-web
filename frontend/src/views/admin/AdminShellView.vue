<script setup lang="ts">
/**
 * 后台远程终端（WebSSH）。
 *
 * - 多标签页并发 SSH 会话（最多 5 个独立标签，保留各自的 Terminal / WebSocket / SFTP 上下文）；
 * - 沉浸式工作区：可折叠左侧主机书签栏与弹窗连接配置（连上后自动折叠，书签支持一键直连）；
 * - 运维增强：WebGL 加速（失败自动降级）、Ctrl+Shift+F 终端内搜索、可点击链接、
 *   自定义快捷命令抽屉、实时 RTT 延迟、选即复制/右键粘贴、日志导出、断线自动重连；
 * - 复用 Rust 网关同一 SSH 会话的 SFTP 文件管理器（含拖拽上传）。
 */
import { SquareTerminal, PanelLeft, Plus, Settings2, FolderOpen, ScrollText, Search, Maximize, Minimize, X, Braces, SlidersHorizontal, ArrowUpRight } from '@lucide/vue'
import { downloadLog } from '../../utils/download'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { onBeforeRouteLeave } from 'vue-router'
import type { SshHost } from '../../api/shell'
import type { ShellTab } from '../../components/shell/shellConnection'
import { SHELL_COLOR_INIT_CMD } from '../../components/shell/shellColors'
import { useShellHosts } from '../../components/shell/useShellHosts'
import { MAX_TABS, useShellTabs } from '../../components/shell/useShellTabs'
import ShellHostsPanel from '../../components/shell/ShellHostsPanel.vue'
import ShellSftpPanel from '../../components/shell/ShellSftpPanel.vue'
import ContentPage from '../../components/ContentPage.vue'
import SelectField, { type SelectOption } from '../../components/SelectField.vue'
import { TERMINAL_THEMES } from '../../components/shell/terminalThemes'
import { useShellPreferences } from '../../composables/useShellPreferences'
import ShellSnippetsDrawer from '../../components/shell/ShellSnippetsDrawer.vue'
import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
import { useToast } from '../../composables/useToast'

const dialog = useDialog()
const toast = useToast()
const utf8Encoder = new TextEncoder()

const authOptions: SelectOption[] = [
  { value: 'password', label: '密码认证', hint: '口令 / PAM' },
  { value: 'key', label: 'SSH 私钥', hint: 'PEM / OpenSSH' },
]

// ---------------- 主题与偏好 ----------------
const DANGER_CMD_RE =
  /rm\s+-[^\n]*r[^\n]*f\s+\/(\s|$|\*)|\bmkfs(\.[a-z0-9]+)?\b|\bdd\s+if=|\b(shutdown|reboot|poweroff|init\s+0)\b|:\(\)\s*\{/i

const prefs = useShellPreferences()
const {
  activeThemeId, activePreset, fontSize, autoColorShell, webglEnabled,
  copyOnSelect, autoReconnect, dangerGuard, sidebarOpen, toggleSidebarPreference,
  openSidebarByDefault,
} = prefs
const configOpen = ref(false)
const preferencesOpen = ref(false)
const sidePanel = ref<'none' | 'sftp' | 'snippets' | 'events'>('none')
const themeMenuOpen = ref(false)
const themeMenuRef = ref<HTMLElement | null>(null)
const isFullscreen = ref(false)
const termStageRef = ref<HTMLDivElement | null>(null)

// ---------------- 终端内搜索 ----------------
const searchOpen = ref(false)
const searchQuery = ref('')
const searchCase = ref(false)
const searchRegex = ref(false)
const searchInputRef = ref<HTMLInputElement | null>(null)

const {
  sidebar, hosts, savingHost, resettingFingerprint, selectedHostId, selectedHost,
  formDirty, form, loadHosts, connectionFromForm, chooseHost, saveBookmark,
  resetFingerprint, pinFingerprint,
} = useShellHosts(configOpen)
const {
  tabs, activeTabId, activeTab, connectedTabCount, anyActiveSession, broadcastMode,
  getRuntime, createTab, selectTab, addNewTab, closeTab, sendTextToTargetTabs,
  setTabMountRef, disconnectTab, syncTabSize,
} = useShellTabs(prefs, configOpen, {
  record: recordEvent,
  fingerprint: pinFingerprint,
  paste: pasteToActiveTerminal,
  search: openSearch,
  closed: socket => { if (pasteSocket === socket) finishPaste() },
})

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

async function connectFromForm() {
  const target = connectionFromForm()
  if (!target) return
  const tab = activeTab.value ?? createTab(target.label)
  if (tab.state === 'connected') {
    const socket = getRuntime(tab.id)?.ws
    const confirmed = await dialog.confirm({
      title: '断开当前标签并重新连接？',
      message: `当前标签正在连接 ${tab.target}，如需并发连接请先点击「＋」新建标签。`,
      confirmText: '重新连接',
      cancelText: '取消',
    })
    if (!confirmed || activeTab.value !== tab || getRuntime(tab.id)?.ws !== socket) return
  }
  await getRuntime(tab.id)?.connection.connect(target)
}

async function quickConnectHost(item: SshHost) {
  if (!item.has_secret) {
    if (await chooseHost(item)) toast.error('该书签未保存凭据，请填写密码或私钥后连接')
    return
  }
  if (!await chooseHost(item, false)) return
  let tab = activeTab.value
  if (!tab || tab.state !== 'idle') {
    if (tabs.length >= MAX_TABS) {
      toast.error(`最多同时打开 ${MAX_TABS} 个终端标签`)
      return
    }
    tab = createTab(item.name)
  }
  await getRuntime(tab.id)?.connection.connect({
    host_id: item.id, host: item.host, port: item.port, username: item.username,
    auth_type: item.auth_type, label: item.name,
  })
}

function reconnectActive() {
  if (activeTab.value) void getRuntime(activeTab.value.id)?.connection.reconnect()
}

// ---------------- 工具栏动作 ----------------
function selectTheme(id: string): void {
  activeThemeId.value = id
  themeMenuOpen.value = false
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
  for (const tab of tabs) {
    const rt = getRuntime(tab.id)
    if (rt?.term) rt.term.options.fontSize = next
  }
  if (activeTab.value) {
    syncTabSize(activeTab.value)
    getRuntime(activeTab.value.id)?.term?.focus()
  }
}

let resizeTimer: number | undefined
function scheduleResize() {
  window.clearTimeout(resizeTimer)
  resizeTimer = window.setTimeout(() => {
    if (activeTab.value) syncTabSize(activeTab.value)
  }, 60)
}

function toggleSidebar(): void {
  toggleSidebarPreference()
  scheduleResize()
}

function toggleConfig(): void {
  configOpen.value = !configOpen.value
  scheduleResize()
}

function toggleSidePanel(panel: 'sftp' | 'snippets' | 'events'): void {
  sidePanel.value = sidePanel.value === panel ? 'none' : panel
  scheduleResize()
}

function toggleAutoColorShell(): void {
  autoColorShell.value = !autoColorShell.value
  if (activeTab.value) getRuntime(activeTab.value.id)?.term?.focus()
}

function toggleWebgl(): void {
  webglEnabled.value = !webglEnabled.value
  for (const tab of tabs) {
    getRuntime(tab.id)?.setWebgl(webglEnabled.value)
  }
  toast.success(webglEnabled.value ? '已启用 WebGL 渲染加速' : '已切换为标准渲染')
}

function toggleCopyOnSelect(): void {
  copyOnSelect.value = !copyOnSelect.value
}

function toggleAutoReconnect(): void {
  autoReconnect.value = !autoReconnect.value
}

function toggleDangerGuard(): void {
  dangerGuard.value = !dangerGuard.value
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
  const socket = rt.ws
  if (!(await confirmIfDangerous(command, '快捷命令'))) return
  const text = autoEnter ? `${command}\n` : command
  if (activeTab.value !== tab || rt.ws !== socket) return
  sendTextToTargetTabs(text)
  rt.term?.focus()
}

function insertPathIntoTerminal(quotedPath: string): void {
  const tab = activeTab.value
  const rt = tab ? getRuntime(tab.id) : undefined
  if (!tab || !rt || tab.state !== 'connected' || !rt.ws || rt.ws.readyState !== WebSocket.OPEN) return
  rt.ws.send(utf8Encoder.encode(`${quotedPath} `))
  rt.term?.focus()
}

interface SessionEvent {
  at: string
  tab: number
  message: string
  level: 'info' | 'warning' | 'error'
}
const events = ref<SessionEvent[]>([])
const eventFilter = ref('')
const onlyCurrent = ref(false)
const issuesOnly = ref(false)
const visibleEvents = computed(() => events.value.filter(e =>
  (!onlyCurrent.value || e.tab === activeTabId.value) && (!issuesOnly.value || e.level !== 'info') &&
  e.message.includes(eventFilter.value.trim())))
function recordEvent(tab: ShellTab, message: string, level: SessionEvent['level'] = 'info') {
  events.value.unshift({at:new Date().toISOString(), tab:tab.id, level, message})
  if (events.value.length > 300) events.value.pop()
}
function exportEvents() {
  downloadLog('ssh-events', visibleEvents.value.map(e => JSON.stringify(e)))
}
const hostInput = ref<HTMLInputElement>()
watch(configOpen, async open => {
  if (!open) {
    await nextTick()
    if (activeTab.value?.state === 'connected') getRuntime(activeTab.value.id)?.term?.focus()
    return
  }
  if (window.innerWidth <= 1024) sidebarOpen.value = false
  await nextTick()
  hostInput.value?.focus()
})
async function exportSessionLog() {
  if (!await dialog.confirm({title:'导出终端输出',message:'将保存当前终端缓冲区，其中可能包含命令、凭据及其他敏感内容。',confirmText:'确认导出'})) return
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
  downloadLog('ssh-output', lines)
  toast.success('终端输出已导出')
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
  const socket = rt.ws
  if (!(await confirmIfDangerous(text, '粘贴内容'))) return
  if (pasteSocket || activeTab.value !== tab || rt.ws !== socket) return
  if (!/[\r\n]/.test(text) && !text.includes('\x1b') && text.length <= 500) {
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
    if (!tab) return
    const socket = getRuntime(tab.id)?.ws
    const text = await navigator.clipboard.readText()
    if (activeTab.value === tab && socket && getRuntime(tab.id)?.ws === socket) await requestPaste(text, tab)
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
  scheduleResize()
}

function onDocClick(event: MouseEvent): void {
  if (!themeMenuOpen.value) return
  if (themeMenuRef.value && !themeMenuRef.value.contains(event.target as Node)) {
    themeMenuOpen.value = false
  }
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape' && sidePanel.value === 'events') {
    toggleSidePanel('events')
    return
  }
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

onMounted(async () => {
  setPageMeta({ title: '远程终端' })
  createTab('终端 1')
  document.addEventListener('fullscreenchange', onFullscreenChange)
  document.addEventListener('click', onDocClick)
  window.addEventListener('keydown', onKeydown)
  window.addEventListener('beforeunload', beforeUnload)
  await loadHosts()
  if (hosts.value.length) openSidebarByDefault()
})

onUnmounted(() => {
  window.clearTimeout(resizeTimer)
  document.removeEventListener('fullscreenchange', onFullscreenChange)
  document.removeEventListener('click', onDocClick)
  window.removeEventListener('keydown', onKeydown)
  window.removeEventListener('beforeunload', beforeUnload)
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

    <div class="head">
      <h1 class="title">远程终端</h1>
      <div class="head__left">
        <button class="button button--sm" :aria-expanded="sidebarOpen" @click="toggleSidebar">
          <PanelLeft :size="16" /> 常用主机
        </button>
        <button class="button button--sm" :aria-expanded="configOpen" @click="toggleConfig">
          <SlidersHorizontal :size="16" /> 连接配置
        </button>
      </div>
    </div>

    <div class="workspace" :class="{ 'is-collapsed': !sidebarOpen }">
      <ShellHostsPanel v-show="sidebarOpen" :sidebar="sidebar" @connect="quickConnectHost" />

      <!-- 右侧：连接配置 + 多标签沉浸式终端舞台 -->
      <div class="main">
        <!-- 沉浸式多标签终端舞台 -->
        <section
          ref="termStageRef"
          class="terminal-stage"
          :class="{ 'is-fullscreen': isFullscreen }"
          :style="{ background: activePreset.stageBg }"
          aria-label="SSH 终端窗口"
        >
        <div v-show="configOpen" class="connect-layer" @click.self="toggleConfig" @keydown.esc.stop="toggleConfig">
        <form role="dialog" aria-label="连接配置" :inert="savingHost" class="connect-card" @submit.prevent="connectFromForm">
          <header><h2>{{ selectedHost ? '编辑连接' : '新建 SSH 连接' }}</h2>
            <button type="button" class="link" aria-label="关闭配置" @click="toggleConfig"><X :size="19"/></button>
          </header>
          <div class="connect-grid">
            <label class="field">
              <span class="field__label">主机地址 *</span>
              <input ref="hostInput" v-model="form.host" class="field__input mono" type="text" required placeholder="IP 或域名" />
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
          </div>

          <div v-if="form.auth_type === 'password'" class="connect-secret">
            <label class="field">
              <span class="field__label">
                登录密码
                <em v-if="selectedHost?.has_secret && selectedHost.auth_type === 'password'">
                  已保存，留空沿用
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
                  已保存，留空沿用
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

          <details class="bookmark-options">
            <summary>书签名称与分组<span>{{ form.name || '默认使用用户名和主机地址' }}</span></summary>
            <div class="bookmark-fields">
            <label class="field">
              <span class="field__label">书签名称</span>
              <input v-model="form.name" class="field__input" type="text" placeholder="例如：腾讯云主站" />
            </label>
            <label class="field">
              <span class="field__label">分组</span>
              <input v-model="form.group_name" class="field__input" type="text" maxlength="40" placeholder="默认 / 生产 / 测试" />
            </label>
            </div>
          </details>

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
        </form>
        </div>

          <div class="console" :inert="configOpen">
          <!-- 标签栏 -->
          <div class="tab-bar">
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
            <div class="tools">
              <button title="SFTP 文件" aria-label="SFTP 文件" :aria-pressed="sidePanel === 'sftp'" @click="toggleSidePanel('sftp')"><FolderOpen :size="16"/><span>文件</span></button>
              <button title="快捷命令" aria-label="快捷命令" :aria-pressed="sidePanel === 'snippets'" @click="toggleSidePanel('snippets')"><Braces :size="16"/><span>命令</span></button>
              <button title="会话日志" aria-label="会话日志" :aria-pressed="sidePanel === 'events'" @click="toggleSidePanel('events')"><ScrollText :size="16"/><span>会话日志</span></button>
              <button v-if="activeTab?.hasTarget" title="搜索终端输出" aria-label="搜索终端输出" @click="openSearch"><Search :size="16"/></button>
              <button title="偏好设置" aria-label="偏好设置" :aria-expanded="preferencesOpen" @click="preferencesOpen = !preferencesOpen"><Settings2 :size="16"/></button>
              <button :title="isFullscreen ? '退出全屏':'全屏'" :aria-label="isFullscreen ? '退出全屏':'全屏'" @click="toggleFullscreen"><Minimize v-if="isFullscreen" :size="16"/><Maximize v-else :size="16"/></button>
            </div>
          </div>
          <div v-show="preferencesOpen" class="terminal-preferences">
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

              <button class="theme-chip" :class="{ 'is-active': autoColorShell }" :aria-pressed="autoColorShell" type="button" title="连接后自动开启 Arch 彩色提示符" @click="toggleAutoColorShell">
                {{ autoColorShell ? '✓ 彩显' : '彩显' }}
              </button>
              <button class="theme-chip" :class="{ 'is-active': webglEnabled }" :aria-pressed="webglEnabled" type="button" title="切换 WebGL GPU 加速渲染（不支持时自动降级）" @click="toggleWebgl">
                WebGL
              </button>
              <button class="theme-chip" :class="{ 'is-active': copyOnSelect }" :aria-pressed="copyOnSelect" type="button" title="鼠标选中文本时自动复制到剪贴板" @click="toggleCopyOnSelect">
                选即复制
              </button>
              <button class="theme-chip" :class="{ 'is-active': autoReconnect }" :aria-pressed="autoReconnect" type="button" title="意外断线时自动指数退避重连（最多 3 次）" @click="toggleAutoReconnect">
                自动重连
              </button>
              <button class="theme-chip" :class="{ 'is-active': dangerGuard }" :aria-pressed="dangerGuard" type="button" title="粘贴或执行高危命令（如 rm -rf /、mkfs、reboot）时二次确认" @click="toggleDangerGuard">
                {{ dangerGuard ? '✓ 高危保护' : '高危保护' }}
              </button>
              <button v-if="activeTab?.state === 'connected'" class="link" type="button" @click="applyShellColors">
                重新彩显
              </button>

              <button class="link" type="button" title="缩小字号" :disabled="fontSize <= 12" @click="adjustFontSize(-1)">A-</button>
              <button class="link" type="button" title="放大字号" :disabled="fontSize >= 20" @click="adjustFontSize(1)">A+</button>
          </div>

          <!-- 终端主体 + 可选右侧 SFTP / 快捷命令抽屉 -->
          <div class="terminal-body">
            <div class="terminal-pane" @paste.capture="onPaste" @contextmenu.prevent="onTerminalContextMenu">
              <div v-if="activeTab && !activeTab.hasTarget" class="welcome">
                <div class="welcome-icon"><SquareTerminal :size="34" :stroke-width="1.6" /></div>
                <h2>连接远程主机</h2>
                <p>通过 SSH 建立会话，使用 SFTP 管理文件</p>
                <button class="button button--primary" type="button" @click="toggleConfig"><Plus :size="17" /> {{ form.host ? '继续配置' : '新建连接' }}</button>
                <div v-if="hosts.length && !sidebarOpen" class="shortcuts">
                  <button v-for="h in hosts.slice(0,3)" :key="h.id" @click="quickConnectHost(h)">{{ h.name }} <ArrowUpRight :size="13"/></button>
                </div>
              </div>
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
                class="terminal-mount" :inert="!tab.hasTarget"
              />
            </div>

            <ShellSftpPanel
              v-if="sidePanel === 'sftp'"
              :connected="activeTab?.state === 'connected'"
              :key="`${activeTab?.id}:${activeTab?.state}`"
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
            <aside v-else-if="sidePanel === 'events'" class="events" aria-label="会话日志">
              <header><h2>会话日志 · {{ visibleEvents.length }}</h2>
                <button aria-label="关闭会话日志" class="link" @click="toggleSidePanel('events')"><X :size="17"/></button>
              </header>
              <small>仅在本页保留最近 300 条事件，不记录命令或凭据。</small>
              <input v-model="eventFilter" type="search" class="field__input" placeholder="搜索事件" aria-label="搜索事件"/>
              <div class="event-actions">
                <button :aria-pressed="onlyCurrent" @click="onlyCurrent = !onlyCurrent">当前标签</button>
                <button :aria-pressed="issuesOnly" @click="issuesOnly = !issuesOnly">仅异常</button>
              </div>
              <ol>
                <li v-for="(e,i) in visibleEvents" :key="i" :class="e.level">
                  <small><time :title="e.at">{{ new Date(e.at).toLocaleTimeString('zh-CN') }}</time> · #{{ e.tab }} · {{ e.level.toUpperCase() }}</small>
                  {{ e.message }}
                </li>
                <li v-if="!visibleEvents.length">没有匹配事件</li>
              </ol>
              <div class="event-actions">
                <button :disabled="!visibleEvents.length" @click="exportEvents">导出事件</button>
                <button v-if="activeTab?.hasTarget" @click="exportSessionLog">导出终端输出</button>
                <button @click="events = []">清空</button>
              </div>
            </aside>
          </div>
          <footer class="status">
      <div class="head__status" :class="`is-${activeTab?.state ?? 'idle'}`">
        <span class="head__dot" aria-hidden="true" />
        <span>{{ statusLabel }}</span>
        <span v-if="activeTab?.rttMs !== null && activeTab?.state === 'connected'" class="mono rtt-badge" :class="rttClass(activeTab.rttMs)">
          {{ activeTab.rttMs }} ms
        </span>
      </div>
            <span v-if="activeTab?.state === 'connected'" :title="activeTab.fingerprint">{{ formatDuration(activeTab.elapsed) }}</span>
            <span v-else class="caption">SSH · {{ connectedTabCount }} / {{ MAX_TABS }} 个连接</span>
            <div class="tools">
              <button v-if="isFullscreen" @click="toggleConfig">连接配置</button>
              <button v-if="activeTab?.state === 'connected'" @click="pasteToActiveTerminal">粘贴</button>
              <button v-if="activeTab?.hasTarget" @click="clearScreen">清屏</button>
              <button v-if="activeTab && activeTab.state !== 'idle'" @click="disconnectTab(activeTab)">{{ activeTab.state === 'connecting' ? '取消连接' : '断开' }}</button>
              <button v-else-if="activeTab?.hasTarget" @click="reconnectActive">重连</button>
              <span v-else class="caption">{{ activePreset.label }} · {{ fontSize }} px</span>
            </div>
          </footer>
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
  grid-template-columns:minmax(0,1fr) 6rem;
  gap: 1rem;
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
  padding: 0.6rem 0.75rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-input);
  color: var(--color-text);
  font-size: var(--text-sm);
}
.field__input:focus { outline: none; border-color: var(--color-accent-border); }
.connect-secret { margin-top: 1rem; }
.connect-secret--key { display: grid; grid-template-columns: 1fr; gap: 0.55rem; }
.connect-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.55rem;
  margin-top: 0.75rem;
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
.terminal-body {
  position:relative;
  display:flex;
  flex:1;
  min-height:0;
  min-width:0;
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

.bookmark-options { margin-top: 1rem; border-block: 1px solid var(--color-border-soft); }
.bookmark-options summary { padding: .8rem 0; font-size: var(--text-sm); cursor: pointer; overflow-wrap:anywhere; }
.bookmark-options summary span { margin-left: .75rem; font-size: var(--text-xs); color: var(--color-text-muted); }
.bookmark-fields { display:grid; gap:1rem; grid-template-columns:repeat(2,minmax(0,1fr)); padding-bottom:1rem; }
.terminal-preferences { display:flex; gap:.65rem; flex-wrap:wrap; padding:.65rem 1rem; align-items:center; }
.terminal-preferences .link {color:inherit}

.title{margin:0}
.head__left .button {display:flex;gap:.45rem}
.workspace {align-items:stretch;gap:.75rem;position:relative}
.field {min-width:0}
.terminal-stage {position:relative;height:max(32rem,calc(100dvh - 11rem))}
.terminal-stage.is-fullscreen {height:100dvh;position:fixed}
.console {display:flex;flex-direction:column;min-height:0;flex:1;container-type:inline-size}
.tab-bar,.terminal-preferences,.status {background:var(--color-surface);color:var(--color-text-muted);border-color:var(--color-border-soft)}
.tab-bar {padding:.4rem .75rem 0;min-height:3.25rem}
.tab-list {align-self:stretch;scrollbar-width:thin}
.tab-item {height:100%;border-radius:.6rem .6rem 0 0;flex-shrink:0}
.tab-item.is-active {background:var(--color-input);border-color:var(--color-border-soft);box-shadow:inset 0 2px var(--color-accent)}
.tab-item__btn {padding:.6rem .7rem;font-size:var(--text-xs)}
.tools,.event-actions,.status {display:flex;align-items:center;gap:.35rem}
.tools {margin-left:auto;flex-shrink:0}
.tab-bar .tools {padding-bottom:.4rem}
.tools button,.event-actions button,.shortcuts button {
  display:inline-flex;align-items:center;justify-content:center;gap:.38rem;
  font:inherit;font-size:var(--text-xs);color:inherit;cursor:pointer;
  padding:.45rem;border:0;border-radius:.45rem;background:transparent;min-height:2rem
}
.tools button:hover,.event-actions button:hover,.tools [aria-pressed=true],.event-actions [aria-pressed=true],.tools [aria-expanded=true],.shortcuts button:hover {
  color:var(--color-accent);background:var(--color-accent-soft)
}
.terminal-preferences {border-top:1px solid var(--color-border-soft)}
.terminal-preferences button {min-height:2rem}
.theme-menu {right:auto;left:0;max-height:12rem;overflow:auto}
.status {padding:.25rem .9rem;gap:.75rem;border-top:1px solid var(--color-border-soft);font-size:var(--text-xs);font-variant-numeric:tabular-nums;min-height:2.6rem}
.status .head__status {border:0;min-width:0;padding:0}
.head__status span:nth-child(2){overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.head__dot,.rtt-badge {flex-shrink:0}
.welcome {position:absolute;inset:0;z-index:2;display:flex;flex-direction:column;justify-content:center;align-items:center;overflow:auto;padding:1rem;text-align:center;color:#f2f1f3;background:radial-gradient(ellipse at center, #20212a77,transparent 65%),#0d1017}
.welcome::before {content:'';position:absolute;inset:0;background-image:radial-gradient(#faf3d526 .8px,transparent 1px);background-size:22px 22px;mask-image:radial-gradient(ellipse,black,transparent 78%);pointer-events:none}
.welcome > * {position:relative;flex-shrink:0}
.welcome-icon {display:grid;place-items:center;width:4rem;height:4rem;border-radius:1.15rem;border:1px solid #ebcc9140;color:#f1d599;background:linear-gradient(140deg,#f9daa12b,#efcf9810);box-shadow:0 0 0 .55rem #e9bd7206,0 0 4rem #e9bd7214;margin-top:auto}
.welcome h2 {margin:1.5rem 0 .5rem;font-size:clamp(1.2rem,2vw,1.55rem);font-weight:600;letter-spacing:.025em}
.welcome p {margin:0 0 1.55rem;line-height:1.7;color:#abb1c0;font-size:var(--text-sm)}
.welcome .button {display:inline-flex;gap:.45rem;align-items:center;padding-inline:1.35rem}
.welcome > :last-child {margin-bottom:auto}
.shortcuts {margin-top:1rem;display:flex;justify-content:center;gap:.5rem;flex-wrap:wrap;max-width:100%}
.shortcuts button {color:#d9c59f;max-width:100%;overflow-wrap:anywhere}
.connect-layer {position:absolute;inset:0;background:#08091099;display:flex;padding:clamp(.5rem,2vw,1.5rem);overflow:auto;z-index:55;backdrop-filter:blur(5px)}
.connect-card {width:min(100%,34rem);padding:clamp(1rem,2vw,1.65rem);margin:auto;min-width:0;container-type:inline-size}
.connect-card header,.events header {display:flex;justify-content:space-between;align-items:center}
.connect-card header {margin-bottom:1.25rem}
.connect-card h2,.events h2 {margin:0;font-size:1rem}
.connect-grid > :nth-child(n+3){grid-column:1/-1}
.connect-actions {margin-top:1rem}
.events {display:flex;flex-direction:column;width:min(21rem,48%);padding:1rem;gap:.75rem;min-height:0;background:var(--color-surface);border-left:1px solid var(--color-border-soft);font-size:var(--text-sm);overflow:auto}
.events small {font-size:var(--text-xs);color:var(--color-text-muted);line-height:1.6;display:block}
.events ol {list-style:none;padding:0;margin:0;overflow:auto;flex:1;min-height:6rem}
.events li {padding:.65rem .4rem;line-height:1.75;border-top:1px solid var(--color-border-soft)}
.events .warning {color:var(--color-warn)}
.events .error {color:var(--color-danger)}
.event-actions {flex-wrap:wrap}
.event-actions button {background:var(--color-input)}
@container (max-width: 46rem) {
  .tab-bar .tools span {display:none}
  .events {position:absolute;inset:0 0 0 auto;z-index:11;width:min(100%,22rem)}
}
@container (max-width: 31rem) {
  .tab-bar {flex-wrap:wrap;gap:.25rem;min-height:auto;padding:.3rem .5rem}
  .tab-list {width:100%}
  .tab-bar .tools {width:100%;justify-content:space-around;padding:0}
  .tools button {min-width:2.25rem;min-height:2.35rem}
  .status .caption,.status .rtt-badge {display:none}
  .status {gap:.25rem;padding:.25rem .5rem}
  .bookmark-fields {grid-template-columns:1fr}
  .search-bar {max-width:95%;flex-wrap:wrap}
}
@media (max-width: 64rem) {
  .workspace {grid-template-columns:minmax(0,1fr)}
  .terminal-stage {height:max(28rem,calc(100dvh - 12rem))}
  .terminal-body {flex-direction:column}
  .terminal-pane,.terminal-mount {min-height:0}
  .head {gap:.6rem}
  .head__left {gap:.4rem}
}
</style>
