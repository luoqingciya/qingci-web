import '@xterm/xterm/css/xterm.css'
import { FitAddon } from '@xterm/addon-fit'
import { SearchAddon } from '@xterm/addon-search'
import { WebLinksAddon } from '@xterm/addon-web-links'
import { WebglAddon } from '@xterm/addon-webgl'
import { Terminal } from '@xterm/xterm'
import type { useShellPreferences } from '../../composables/useShellPreferences'

interface TerminalHooks {
  isActive: () => boolean
  resize: (cols: number, rows: number) => void
  input: (data: string) => void
  paste: () => void
  search: () => void
}

/** xterm、附加组件和尺寸监听随标签创建/释放，重连不重新创建 DOM。 */
export function createShellTerminal(prefs: ReturnType<typeof useShellPreferences>, hooks: TerminalHooks) {
  let term: Terminal | null = null
  let mountEl: HTMLDivElement | null = null
  let webgl: WebglAddon | null = null
  let observer: ResizeObserver | null = null
  let resizeFrame: number | null = null
  let disposed = false
  const fit = new FitAddon()
  const search = new SearchAddon()

  function setWebgl(enabled: boolean) {
    if (!enabled) {
      const addon = webgl
      webgl = null
      try {
        addon?.dispose()
      } catch {
        // 上下文可能已经释放。
      }
      return
    }
    if (!term || webgl) return
    try {
      const addon = new WebglAddon()
      webgl = addon
      addon.onContextLoss(() => {
        if (webgl === addon) setWebgl(false)
      })
      term.loadAddon(addon)
    } catch {
      setWebgl(false)
    }
  }

  function syncSize() {
    if (!term || !mountEl?.offsetWidth || !mountEl.offsetHeight || !hooks.isActive()) return
    try {
      fit.fit()
    } catch {
      return
    }
    hooks.resize(term.cols, term.rows)
  }

  function copySelection() {
    const text = term?.getSelection()
    if (text) void navigator.clipboard?.writeText(text).catch(() => {})
  }

  function mount(el: unknown) {
    mountEl = el instanceof HTMLDivElement ? el : null
    if (term || !mountEl || disposed) return
    term = new Terminal({
      cursorBlink: true,
      fontFamily: 'ui-monospace, "JetBrains Mono", "SFMono-Regular", Menlo, Monaco, Consolas, monospace',
      fontSize: prefs.fontSize.value,
      lineHeight: 1.35,
      scrollback: 10000,
      theme: prefs.activePreset.value.theme,
    })
    term.loadAddon(fit)
    term.loadAddon(search)
    term.loadAddon(new WebLinksAddon())
    term.open(mountEl)
    setWebgl(prefs.webglEnabled.value)
    syncSize()

    term.onData(hooks.input)
    term.onSelectionChange(() => {
      if (prefs.copyOnSelect.value) copySelection()
    })
    term.attachCustomKeyEventHandler((event) => {
      if (event.type !== 'keydown' || !event.ctrlKey || !event.shiftKey) return true
      switch (event.key.toLowerCase()) {
        case 'c':
          copySelection()
          return false
        case 'v':
          event.preventDefault()
          hooks.paste()
          return false
        case 'f':
          event.preventDefault()
          hooks.search()
          return false
        default: return true
      }
    })

    observer = new ResizeObserver(() => {
      if (disposed || resizeFrame !== null) return
      resizeFrame = window.requestAnimationFrame(() => {
        resizeFrame = null
        syncSize()
      })
    })
    observer.observe(mountEl)
  }

  function dispose() {
    if (disposed) return
    disposed = true
    observer?.disconnect()
    if (resizeFrame !== null) window.cancelAnimationFrame(resizeFrame)
    setWebgl(false)
    term?.dispose()
    term = null
    mountEl = null
  }

  return { mount, syncSize, setWebgl, dispose, search, get term() { return term } }
}
