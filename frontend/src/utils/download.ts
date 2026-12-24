/**
 * 需携带鉴权 Cookie 的文件下载工具。
 *
 * 不能直接用 `<a href>`：下载接口成功时返回字节流、失败（如 401/500）时返回统一响应
 * 信封的 JSON，直接导航会把用户送到满屏 JSON 的裸页上。先用 fetch 检查响应类型，
 * 失败直接抛出可读错误文案，成功再通过 Blob URL 触发下载。
 */

/** 从 `Content-Disposition` 里取文件名（兼容 RFC 5987 `filename*`）。 */
function filenameFrom(disposition: string | null, fallback: string): string {
  if (!disposition) return fallback
  const star = /filename\*=UTF-8''([^;]+)/i.exec(disposition)
  if (star?.[1]) {
    try {
      return decodeURIComponent(star[1])
    } catch {
      return fallback
    }
  }
  const plain = /filename="?([^";]+)"?/i.exec(disposition)
  return plain?.[1] ?? fallback
}

export async function downloadAuthenticatedFile(
  url: string,
  fallbackFilename: string,
): Promise<void> {
  const response = await fetch(url, {
    credentials: 'same-origin',
    headers: { Accept: '*/*' },
  })

  const contentType = response.headers.get('content-type') ?? ''
  const disposition = response.headers.get('content-disposition') ?? ''
  const isAttachment = /\battachment\b/i.test(disposition)
  if (!response.ok || (contentType.includes('application/json') && !isAttachment)) {
    const body = (await response.json().catch(() => null)) as { message?: string } | null
    throw new Error(body?.message || `下载失败（HTTP ${response.status}）`)
  }

  const blob = await response.blob()
  const filename = filenameFrom(response.headers.get('content-disposition'), fallbackFilename)
  const objectUrl = URL.createObjectURL(blob)
  const anchor = document.createElement('a')
  anchor.href = objectUrl
  anchor.download = filename
  document.body.appendChild(anchor)
  anchor.click()
  anchor.remove()
  window.setTimeout(() => URL.revokeObjectURL(objectUrl), 10_000)
}

export function downloadLog(name: string, lines: string[]) {
  const url = URL.createObjectURL(new Blob([lines.join('\n') + '\n'], {type:'text/plain;charset=utf-8'}))
  const a = document.createElement('a')
  a.href = url
  a.download = name + '-' + new Date().toISOString().replace(/[:.]/g, '-') + '.log'
  a.click()
  window.setTimeout(() => URL.revokeObjectURL(url), 1000)
}
