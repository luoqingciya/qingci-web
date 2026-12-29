import { effectScope, shallowRef } from 'vue'
import { expect, it, vi } from 'vitest'
import { useSftpDirectory } from './useSftpDirectory'
import type { SftpClientApi, SftpEntry } from './sftpClient'

function setup() {
  const requests: {
    resolve: (value: { path: string; entries: SftpEntry[] }) => void
    reject: (error: Error) => void
  }[] = []
  const list = vi.fn(() => new Promise((resolve, reject) => requests.push({ resolve, reject })))
  const client = shallowRef<SftpClientApi | null>({ list } as unknown as SftpClientApi)
  const scope = effectScope()
  const directory = scope.run(() => useSftpDirectory(() => client.value))!
  return { requests, directory, client, scope }
}

it('目录交叠加载时旧结果和异常不能覆盖最后一次导航', async () => {
  const { requests, directory, scope } = setup()
  const first = directory.navigate('/slow')
  const second = directory.navigate('/actual')
  requests[0].resolve({ path: '/', entries: [] })
  await Promise.resolve()
  expect(directory.loading.value).toBe(true)
  requests[2].resolve({ path: '/actual', entries: [] })
  await second
  requests[1].reject(new Error('失效的请求'))
  await first
  expect(directory.currentPath.value).toBe('/actual')
  expect(directory.error.value).toBe('')
  expect(directory.loading.value).toBe(false)
  scope.stop()
})

it('连接切换及组件销毁使旧请求失效', async () => {
  const { requests, directory, client, scope } = setup()
  const original = client.value!
  client.value = null
  requests[0].resolve({ path: '/old', entries: [] })
  await Promise.resolve()
  expect(directory.currentPath.value).toBe('.')
  expect(directory.loading.value).toBe(false)
  expect(directory.isCurrent(original)).toBe(false)
  client.value = original
  scope.stop()
  expect(directory.isCurrent(original)).toBe(false)
  requests[1].resolve({ path: '/gone', entries: [] })
  await Promise.resolve()
  expect(directory.currentPath.value).toBe('.')
})

it('文件操作完成时只刷新原目录，不打断正在进行的导航', async () => {
  const { requests, client, directory, scope } = setup()
  const api = client.value!
  requests[0].resolve({ path: '/old', entries: [] })
  await Promise.resolve()
  const pending = directory.navigate('/new')
  await directory.refreshAfterChange(api, '/old')
  expect(requests).toHaveLength(2)
  requests[1].resolve({ path: '/new', entries: [] })
  await pending
  await directory.refreshAfterChange(api, '/old')
  expect(requests).toHaveLength(2)
  const reload = directory.refreshAfterChange(api, '/new')
  expect(requests).toHaveLength(3)
  requests[2].resolve({ path: '/new', entries: [] })
  await reload
  expect(directory.currentPath.value).toBe('/new')
  scope.stop()
})
