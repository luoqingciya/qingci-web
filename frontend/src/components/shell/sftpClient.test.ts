import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { createSftpClient } from './sftpClient'

function setup() {
  const sent: Record<string, unknown>[] = []
  const socket = {
    readyState: 1,
    send(data: string) { sent.push(JSON.parse(data)) },
  }
  const client = createSftpClient(socket as WebSocket)
  const ack = () => client.receive({ type: 'sftp_op_result', req_id: sent.at(-1)?.req_id, ok: true })
  return { ...client, socket, sent, ack }
}

beforeEach(() => {
  vi.useFakeTimers()
  vi.stubGlobal('WebSocket', { OPEN: 1 })
})
afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

it('并发请求依照 req_id 完成，迟到的回复不影响其他请求', async () => {
  const { api, sent, receive } = setup()
  const a = api.list('/a')
  const b = api.list('/b')
  const result = { type: 'sftp_list_result', entries: [] }
  receive({ ...result, path: '/b', req_id: sent[1].req_id })
  receive({ ...result, path: '/other', req_id: sent[1].req_id })
  receive({ ...result, path: '/a', req_id: sent[0].req_id })
  await expect(a).resolves.toEqual({ path: '/a', entries: [] })
  await expect(b).resolves.toEqual({ path: '/b', entries: [] })
  expect(vi.getTimerCount()).toBe(0)
})

it('上传逐块等待 ACK，未将整个文件装入内存', async () => {
  const { api, sent, ack } = setup()
  const chunkSize = 192 * 1024
  const file = new File([new Uint8Array(chunkSize), 'x'], 'test')
  const readEntireFile = vi.spyOn(file, 'arrayBuffer')
  const readSlice = vi.spyOn(file, 'slice')
  const progress = vi.fn()
  const upload = api.upload('/tmp/', file, progress)
  expect(readSlice).not.toHaveBeenCalled()
  const { req_id } = sent[0]
  expect(sent[0]).toEqual({ req_id, type: 'sftp_upload_start', total_size: file.size, path: '/tmp/test' })
  ack()
  await vi.advanceTimersByTimeAsync(1)
  expect(readSlice).toHaveBeenCalledTimes(1)
  expect(sent[1]).toMatchObject({ req_id, type: 'sftp_upload_chunk', offset: 0, done: false })
  ack()
  await vi.advanceTimersByTimeAsync(1)
  expect(sent[2]).toMatchObject({ req_id, offset: chunkSize, done: true, data_b64: btoa('x') })
  ack()
  await upload
  expect(readEntireFile).not.toHaveBeenCalled()
  expect(progress.mock.calls).toEqual([[chunkSize, file.size], [file.size, file.size]])
  expect(vi.getTimerCount()).toBe(0)
})

it('空文件也有终止块，关闭后拒绝排队及随后发起的请求', async () => {
  const { api, sent, ack, close } = setup()
  const upload = api.upload('/', new File([], 'empty'))
  ack()
  await vi.advanceTimersByTimeAsync(1)
  expect(sent[1]).toMatchObject({ offset: 0, done: true, data_b64: '' })
  const download = api.download('/x')
  close()
  await expect(upload).rejects.toThrow('连接已断开')
  await expect(download).rejects.toThrow('连接已断开')
  await expect(api.mkdir('/x')).rejects.toThrow('SSH 会话未连接')
  expect(sent).toHaveLength(3)
  expect(vi.getTimerCount()).toBe(0)
})

it('读取本地分块时发生断连，旧上传不会继续', async () => {
  const { api, sent, ack, close } = setup()
  const upload = api.upload('/', new File(['abc'], 'text'))
  ack()
  close()
  await expect(upload).rejects.toThrow('SSH 会话未连接')
  expect(sent).toHaveLength(1)
  expect(vi.getTimerCount()).toBe(0)
})

it('下载支持二进制分片并拒绝截断的归档', async () => {
  const { api, sent, receive } = setup()
  const progress = vi.fn()
  const download = api.download('/a', progress)
  const chunk = { type: 'sftp_download_chunk', req_id: sent[0].req_id, name: 'a', total_size: 3 }
  receive({ ...chunk, offset: 2, data_b64: btoa('\x00\xff'), done: false })
  receive({ ...chunk, offset: 3, data_b64: btoa('x'), done: true })
  const { blob, name } = await download
  expect(name).toBe('a')
  expect([...new Uint8Array(await blob.arrayBuffer())]).toEqual([0, 255, 120])
  expect(progress.mock.calls).toEqual([[2, 3], [3, 3]])
  const archive = api.downloadArchive('/etc')
  receive({ ...chunk, req_id: sent[1].req_id, offset: 0, done: true })
  await expect(archive).rejects.toThrow('不完整')
  expect(vi.getTimerCount()).toBe(0)
})

it('持续收到数据时允许下载超过三分钟，停滞后仍能超时释放', async () => {
  const { api, sent, receive } = setup()
  const download = api.download('/slow')
  const chunk = { type: 'sftp_download_chunk', total_size: 2, name: 'slow', data_b64: btoa('x') }
  vi.advanceTimersByTime(120_000)
  receive({ ...chunk, req_id: sent[0].req_id, offset: 1, done: false })
  vi.advanceTimersByTime(120_000)
  receive({ ...chunk, req_id: sent[0].req_id, offset: 2, done: true })
  expect(await (await download).blob.text()).toBe('xx')
  const stalled = api.download('/stalled')
  receive({ ...chunk, req_id: sent[1].req_id, offset: 1, done: false })
  vi.advanceTimersByTime(180_000)
  await expect(stalled).rejects.toThrow('下载超时')
  expect(vi.getTimerCount()).toBe(0)
})

it('超时、网关错误及发送异常都释放请求和定时器', async () => {
  const { api, socket, sent, receive } = setup()
  const slow = api.list('.')
  vi.advanceTimersByTime(20_000)
  await expect(slow).rejects.toThrow('SFTP 请求超时')
  const failed = api.readText('/not-found')
  receive({ req_id: sent[1].req_id, type: 'sftp_error', message: '文件不存在' })
  await expect(failed).rejects.toThrow('文件不存在')
  socket.send = () => { throw new Error('传输失败') }
  await expect(api.chmod('/x', 0o600)).rejects.toThrow('传输失败')
  expect(vi.getTimerCount()).toBe(0)
})
