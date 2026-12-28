import { computed, ref, watch } from 'vue'
import { TERMINAL_THEMES } from '../components/shell/terminalThemes'

// 保留已有键名及 0/1 格式。连接信息和终端内容不进入偏好存储。
function read(key: string): string | null {
  try {
    return window.localStorage.getItem('qingci_shell_' + key)
  } catch {
    return null
  }
}

function save(key: string, value: string) {
  try {
    window.localStorage.setItem('qingci_shell_' + key, value)
  } catch {
    // 禁用本地存储时，设置仍在本次会话内有效。
  }
}

function flag(key: string, fallback = true) {
  const saved = read(key)
  const enabled = ref(saved === '1' || (saved !== '0' && fallback))
  watch(enabled, value => save(key, value ? '1' : '0'), { flush: 'sync' })
  return enabled
}

function theme(id: string | null) {
  return TERMINAL_THEMES.find(item => item.id === id) ?? TERMINAL_THEMES[0]!
}

export function useShellPreferences() {
  const activeThemeId = ref(theme(read('theme')).id)
  const activePreset = computed(() => theme(activeThemeId.value))
  const size = Number(read('font_size'))
  const fontSize = ref(size >= 12 && size <= 20 ? size : 14)
  watch(activeThemeId, id => save('theme', id), { flush: 'sync' })
  watch(fontSize, value => save('font_size', String(value)), { flush: 'sync' })

  // 窄屏自动收起侧栏时保留用户在桌面上的选择。
  const sidebarOpen = ref(read('sidebar_open') === '1' && window.innerWidth > 1024)
  function toggleSidebarPreference() {
    sidebarOpen.value = !sidebarOpen.value
    save('sidebar_open', sidebarOpen.value ? '1' : '0')
  }
  function openSidebarByDefault() {
    if (!read('sidebar_open') && window.innerWidth > 1024) sidebarOpen.value = true
  }

  return {
    activeThemeId,
    activePreset,
    fontSize,
    sidebarOpen,
    toggleSidebarPreference,
    openSidebarByDefault,
    autoColorShell: flag('auto_color'),
    webglEnabled: flag('webgl'),
    copyOnSelect: flag('copy_on_select', false),
    autoReconnect: flag('auto_reconnect'),
    dangerGuard: flag('danger_guard'),
  }
}
