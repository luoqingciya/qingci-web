/** 每个 SSH 连接独占一个客户端，请求不会在标签重连后转发到新的主机。 */
export interface SftpEntry {
  name: string
  path: string
  is_dir: boolean
  is_symlink: boolean
  size: number
  permissions: string
  mode_octal?: number
  modified: number | null
}

export interface SftpClientApi {
  list: (path: string) => Promise<{ path: string; entries: SftpEntry[] }>
  mkdir: (path: string) => Promise<void>
  rename: (oldPath: string, newPath: string) => Promise<void>
  remove: (path: string, isDir: boolean) => Promise<void>
  download: (path: string, onProgress?: (loaded: number, total: number) => void) => Promise<{ name: string; blob: Blob }>
  downloadArchive: (path: string, onProgress?: (loaded: number, total: number) => void) => Promise<{ name: string; blob: Blob }>
  upload: (dirPath: string, file: File, onProgress?: (loaded: number, total: number) => void) => Promise<void>
  readText: (path: string) => Promise<{ path: string; content: string; size: number; mode_octal: number }>
  writeText: (path: string, content: string) => Promise<void>
  chmod: (path: string, mode: number) => Promise<void>
}

type Message = Record<string, unknown>
type Progress = (loaded: number, total: number) => void
interface RequestOptions {
  id?: string
  timeout?: number
  timeoutMessage?: string
  onChunk?: (msg: Message) => void
}
interface Pending {
  receive: (msg: Message) => void
  fail: (error: Error) => void
}

// 每个分块均等待网关确认。只在收到上一段的 ACK 之后才从本地文件读取下一段。
const CHUNK_BYTES = 192 * 1024

function encode(bytes: Uint8Array): string {
  let binary = ''
  for (let i = 0; i < bytes.length; i += 0x8000) {
    binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000))
  }
  return btoa(binary)
}

export function createSftpClient(socket: WebSocket) {
  let closed = false
  let sequence = 0
  const nextId = () => `sftp-${++sequence}`
  const pending = new Map<string, Pending>()

  function request(payload: Message, options: RequestOptions = {}): Promise<Message> {
    if (closed || socket.readyState !== WebSocket.OPEN) {
      return Promise.reject(new Error('SSH 会话未连接'))
    }
    const id = options.id ?? nextId()
    return new Promise<Message>((resolve, reject) => {
      const expire = () => fail(new Error(options.timeoutMessage ?? 'SFTP 请求超时'))
      const timeout = options.timeout ?? 20_000
      let timer = setTimeout(expire, timeout)
      function release() {
        clearTimeout(timer)
        pending.delete(id)
      }
      function fail(error: Error) {
        release()
        reject(error)
      }
      function receive(msg: Message) {
        if (msg.type === 'sftp_error' || msg.ok === false) {
          fail(new Error(String(msg.message || 'SFTP 操作失败')))
          return
        }
        if (options.onChunk) {
          if (msg.type !== 'sftp_download_chunk') return
          try {
            options.onChunk(msg)
          } catch (error) {
            fail(error instanceof Error ? error : new Error('下载数据异常'))
            return
          }
          if (!msg.done) {
            // 下载按无数据的时长超时，慢速传输持续收到有效数据时继续等待。
            if (msg.data_b64) {
              clearTimeout(timer)
              timer = setTimeout(expire, timeout)
            }
            return
          }
        }
        release()
        resolve(msg)
      }
      pending.set(id, { receive, fail })
      try {
        socket.send(JSON.stringify({ ...payload, req_id: id }))
      } catch (error) {
        fail(error instanceof Error ? error : new Error('发送 SFTP 请求失败'))
      }
    })
  }

  async function download(path: string, archive: boolean, progress?: Progress) {
    const chunks: BlobPart[] = []
    let loaded = 0
    const res = await request({
      type: archive ? 'sftp_download_archive' : 'sftp_download', path,
    }, {
      timeout: archive ? 240_000 : 180_000,
      timeoutMessage: archive ? 'SFTP 目录打包下载超时' : 'SFTP 下载超时',
      onChunk(msg) {
        const data = atob(String(msg.data_b64 ?? ''))
        const total = Number(msg.total_size)
        loaded += data.length
        if (loaded !== msg.offset || (msg.done && total > 0 && loaded !== total)) {
          throw new Error('SFTP 下载数据不完整')
        }
        if (data) {
          const bytes = new Uint8Array(data.length)
          for (let i = 0; i < data.length; i++) bytes[i] = data.charCodeAt(i)
          chunks.push(bytes)
        }
        progress?.(loaded, total)
      },
    })
    return {
      name: String(res.name || 'download'),
      blob: new Blob(chunks, { type: 'application/octet-stream' }),
    }
  }

  const api: SftpClientApi = {
    async list(path) {
      const res = await request({ type: 'sftp_list', path })
      return { path: String(res.path), entries: res.entries as SftpEntry[] }
    },
    async mkdir(path) {
      await request({ type: 'sftp_mkdir', path })
    },
    async rename(oldPath, newPath) {
      await request({ type: 'sftp_rename', old_path: oldPath, new_path: newPath })
    },
    async remove(path, isDir) {
      await request({ type: 'sftp_remove', path, is_dir: isDir })
    },
    download: (path, progress) => download(path, false, progress),
    downloadArchive: (path, progress) => download(path, true, progress),
    async readText(path) {
      const msg = await request({ type: 'sftp_read_text', path }, { timeout: 30_000 })
      return {
        path: String(msg.path || ''),
        content: String(msg.content || ''),
        size: Number(msg.size || 0),
        mode_octal: Number(msg.mode_octal ?? 0o644),
      }
    },
    async writeText(path, content) {
      await request({ type: 'sftp_write_text', path, content }, { timeout: 30_000 })
    },
    async chmod(path, mode) {
      await request({ type: 'sftp_chmod', path, mode })
    },
    async upload(dirPath, file, onProgress) {
      const path = `${dirPath.replace(/\/+$/, '')}/${file.name}`
      const options = { id: nextId(), timeout: 45_000, timeoutMessage: 'SFTP 上传超时' }
      await request({ type: 'sftp_upload_start', path, total_size: file.size }, options)

      // 空文件也要以 done=true 的空块结束。
      let offset = 0
      do {
        const end = Math.min(file.size, offset + CHUNK_BYTES)
        const bytes = new Uint8Array(await file.slice(offset, end).arrayBuffer())
        await request({
          type: 'sftp_upload_chunk', offset, data_b64: encode(bytes), done: end === file.size,
        }, options)
        offset = end
        onProgress?.(offset, file.size)
      } while (offset < file.size)
    },
  }

  return {
    api,
    receive(msg: Message) {
      if (typeof msg.req_id === 'string') pending.get(msg.req_id)?.receive(msg)
    },
    close() {
      closed = true
      for (const request of pending.values()) request.fail(new Error('连接已断开'))
    },
  }
}
