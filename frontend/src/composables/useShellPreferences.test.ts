import { effectScope } from 'vue'
import { afterEach, expect, it, vi } from 'vitest'
import { useShellPreferences } from './useShellPreferences'

function setup(initial: Record<string, string>, width = 1280) {
  const storage = new Map(Object.entries(initial))
  vi.stubGlobal('window', {
    innerWidth: width,
    localStorage: { getItem: storage.get.bind(storage), setItem: storage.set.bind(storage) },
  })
  const scope = effectScope()
  const prefs = scope.run(useShellPreferences)!
  return { prefs, storage, scope }
}

afterEach(() => vi.unstubAllGlobals())

it('读取旧偏好并按原键名保存，移动端自动收起不覆盖桌面选择', () => {
  const { prefs, storage, scope } = setup({
    qingci_shell_theme: 'matrix',
    qingci_shell_font_size: '17',
    qingci_shell_sidebar_open: '1',
    qingci_shell_webgl: '0',
  }, 400)
  expect(prefs.activePreset.value.id).toBe('matrix')
  expect(prefs.fontSize.value).toBe(17)
  expect(prefs.webglEnabled.value).toBe(false)
  prefs.openSidebarByDefault()
  expect(prefs.sidebarOpen.value).toBe(false)
  expect(storage.get('qingci_shell_sidebar_open')).toBe('1')
  prefs.activeThemeId.value = 'dracula'
  prefs.webglEnabled.value = true
  expect(storage.get('qingci_shell_webgl')).toBe('1')
  expect(storage.get('qingci_shell_theme')).toBe('dracula')
  scope.stop()
})

it('无效设置恢复默认值，手动关闭侧栏后不再自动打开', () => {
  const { prefs, scope } = setup({ qingci_shell_theme: 'invalid', qingci_shell_font_size: '500' })
  expect(prefs.activePreset.value.id).toBe('arch')
  expect(prefs.fontSize.value).toBe(14)
  expect(prefs.dangerGuard.value).toBe(true)
  expect(prefs.copyOnSelect.value).toBe(false)
  prefs.openSidebarByDefault()
  expect(prefs.sidebarOpen.value).toBe(true)
  prefs.toggleSidebarPreference()
  prefs.openSidebarByDefault()
  expect(prefs.sidebarOpen.value).toBe(false)
  scope.stop()
})
