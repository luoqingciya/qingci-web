import { afterEach, expect, it, vi } from 'vitest'
import { START_LOCATION } from 'vue-router'
import { pageScroll } from './scroll'

const target = { ...START_LOCATION, path: '/blog/archive', meta: { restoreList: true } }
const previous = { ...START_LOCATION, path: '/blog' }
const position = { top: 420, left: 0 }

function startRestore() {
  let check!: () => void
  let path = previous.path
  let current = true
  const disconnect = vi.fn()
  vi.stubGlobal('window', { setTimeout, clearTimeout })
  vi.stubGlobal('MutationObserver', class {
    constructor(callback: () => void) { check = callback }
    observe() {}
    disconnect = disconnect
  })
  vi.stubGlobal('document', {
    body: {},
    querySelectorAll: () => [{ getAttribute: () => path }],
  })
  const result = pageScroll(() => current)(target, previous, position)
  return {
    result, disconnect,
    ready() { path = target.path; check() },
    leave() { current = false; check() },
  }
}

afterEach(() => vi.unstubAllGlobals())

it('离场中的旧列表不能提前触发新列表的滚动恢复', async () => {
  const restore = startRestore()
  expect(restore.disconnect).not.toHaveBeenCalled()
  restore.ready()
  expect(await restore.result).toEqual(position)
  expect(restore.disconnect).toHaveBeenCalledOnce()
})

it('在目标列表就绪前离开则取消恢复并断开观察', async () => {
  const restore = startRestore()
  restore.leave()
  expect(await restore.result).toBe(false)
  expect(restore.disconnect).toHaveBeenCalledOnce()
})
