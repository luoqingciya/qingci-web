import { publicUrl } from './nav'
import QRCode from 'qrcode'
import type { PagePreview } from '../composables/usePageMeta'

function load(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image()
    const timer = window.setTimeout(() => { img.src = ''; reject(new Error('封面超时')) }, 6000)
    img.referrerPolicy = 'no-referrer'
    img.crossOrigin = 'anonymous'
    img.onload = () => { clearTimeout(timer); resolve(img) }
    img.onerror = () => { clearTimeout(timer); reject(new Error('封面不可用')) }
    img.src = src
  })
}

function lines(ctx: CanvasRenderingContext2D, text: string, y: number, width: number, height: number, max: number) {
  const chars = [...text.replace(/\s+/g, ' ').trim()]
  let line = ''
  for (const char of chars) {
    if (ctx.measureText(line + char).width > width) {
      if (--max === 0) {
        line = [...line].slice(0, -1).join('') + '…'
        break
      }
      ctx.fillText(line, 64, y, width)
      y += height
      line = ''
    }
    line += char
  }
  ctx.fillText(line, 64, y, width)
  return y + height
}

export async function shareImage(page: PagePreview, poster: boolean) {
  const qr = await QRCode.toCanvas(page.url, {
    width: 768, margin: 4, errorCorrectionLevel: 'M', color: { dark: '#11141e', light: '#ffffff' },
  })
  if (!poster) return qr.toDataURL('image/png')

  const canvas = document.createElement('canvas')
  canvas.width = 960
  canvas.height = 1344
  const ctx = canvas.getContext('2d')!
  ctx.fillStyle = '#161923'
  ctx.fillRect(0, 0, 960, 1344)
  // 同站图片走当前子域，避免主域无 CORS 响应头导致画布不可导出。
  const url = new URL(page.image)
  const sameSite = url.origin === location.origin || url.origin === new URL(publicUrl()).origin
  const src = sameSite && (url.pathname.startsWith('/uploads/') || url.pathname === '/lake-card.jpg')
    ? url.pathname + url.search : url.href
  const img = await load(src).catch(() => load('/lake-card.jpg')).catch(() => null)
  if (img) {
    const scale = Math.max(960 / img.width, 560 / img.height)
    const w = 960 / scale
    const h = 560 / scale
    ctx.drawImage(img, (img.width - w) / 2, (img.height - h) / 2, w, h, 0, 0, 960, 560)
  }
  const fade = ctx.createLinearGradient(0, 290, 0, 560)
  fade.addColorStop(0, 'rgba(22,25,35,0)')
  fade.addColorStop(1, '#161923')
  ctx.fillStyle = fade
  ctx.fillRect(0, 290, 960, 270)
  ctx.fillStyle = '#ebd49c'
  ctx.font = '600 34px serif'
  lines(ctx, page.siteName, 548, 820, 44, 1)
  ctx.fillStyle = '#fbf9ef'
  ctx.font = 'bold 58px serif'
  const bottom = lines(ctx, page.title, 658, 832, 82, 2)
  ctx.fillStyle = '#c7c9d5'
  ctx.font = '32px sans-serif'
  if (page.description !== page.title) lines(ctx, page.description, bottom + 8, 832, 50, 3)
  ctx.fillStyle = '#494754'
  ctx.fillRect(64, 990, 832, 2)
  ctx.imageSmoothingEnabled = false
  ctx.drawImage(qr, 632, 1036, 264, 264)
  ctx.fillStyle = '#ebd49c'
  ctx.font = '600 38px serif'
  ctx.fillText('扫码阅读全文', 64, 1150)
  ctx.fillStyle = '#c7c9d5'
  ctx.font = '28px sans-serif'
  lines(ctx, new URL(page.url).host, 1210, 530, 40, 1)
  return canvas.toDataURL('image/png')
}
