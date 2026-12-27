import { computed, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue'
import type { Face } from './logic'
import { recognizeFace, type CellReading } from './vision'

// 取景框与取样区域共用相同的边距，覆盖线不参与像素识别。
export const frameSize = 480
export const margin = 48

export function useCubeCapture() {
  const video = useTemplateRef<HTMLVideoElement>('video')
  const canvas = useTemplateRef<HTMLCanvasElement>('canvas')
  const samples = ref<CellReading[]>([])
  const corrections = ref<(Face | undefined)[]>([])
  const readings = computed(() => samples.value.map((sample, i) => {
    const color = corrections.value[i]
    return color ? { color, uncertain: false } : sample
  }))
  const error = ref('')
  const busy = ref<'camera' | 'photo' | ''>('')
  const live = ref(false)
  const zoom = ref(1)
  const reviewing = computed(() => readings.value.length > 0)
  let stream: MediaStream | undefined
  let request = 0
  let source: HTMLCanvasElement | undefined
  let pending = 0
  let rotation = 0
  let x = 0
  let y = 0
  let pointer: PointerEvent | undefined

  function stopCamera() {
    request++
    stream?.getTracks().forEach(track => track.stop())
    stream = undefined
    if (video.value) video.value.srcObject = null
    live.value = false
    busy.value = ''
  }

  async function openCamera() {
    if (!navigator.mediaDevices?.getUserMedia) {
      error.value = '当前环境无法使用相机，请用 HTTPS 打开或选择照片。'
      return
    }
    error.value = ''
    busy.value = 'camera'
    const id = ++request
    try {
      const media = await navigator.mediaDevices.getUserMedia({
        audio: false, video: { facingMode: { ideal: 'environment' }, width: { ideal: 1280 } },
      })
      if (id !== request || !video.value) {
        media.getTracks().forEach(track => track.stop())
        return
      }
      stream = media
      media.getVideoTracks()[0].onended = () => {
        if (stream === media) stopCamera()
      }
      video.value.srcObject = media
      await video.value.play()
      if (id !== request) return
      resetFrame()
      live.value = true
      busy.value = ''
    } catch {
      if (id !== request) return
      stopCamera()
      error.value = '无法打开相机，请检查权限和设备，或选择照片。'
    }
  }

  function resetFrame() {
    cancelAnimationFrame(pending)
    pending = 0
    source = pointer = undefined
    samples.value = []
    corrections.value = []
    error.value = ''
    zoom.value = 1
    x = y = rotation = 0
  }

  function recognize() {
    cancelAnimationFrame(pending)
    pending = 0
    if (!source || !canvas.value) return
    const ctx = canvas.value.getContext('2d', { willReadFrequently: true })!
    const scale = frameSize / Math.min(source.width, source.height) * zoom.value
    // 限制平移范围，避免整张图被拖出视野。
    const clamp = (v: number, size: number) => Math.sign(v) * Math.min(Math.abs(v), size * scale / 2)
    x = clamp(x, rotation % 2 ? source.height : source.width)
    y = clamp(y, rotation % 2 ? source.width : source.height)
    ctx.clearRect(0, 0, frameSize, frameSize)
    ctx.save()
    ctx.translate(frameSize / 2 + x, frameSize / 2 + y)
    ctx.rotate(rotation * Math.PI / 2)
    ctx.scale(scale, scale)
    ctx.drawImage(source, -source.width / 2, -source.height / 2)
    ctx.restore()
    const side = frameSize - margin * 2
    samples.value = recognizeFace(ctx.getImageData(margin, margin, side, side))
  }

  function queueRecognition() {
    if (source && !pending) pending = requestAnimationFrame(recognize)
  }

  function flush() {
    if (pending) recognize()
  }

  // 冻结一帧，限制后续拖动时的图像大小，避免反复缩放原始高像素照片。
  function snapshot(image: HTMLVideoElement | HTMLImageElement, width: number, height: number) {
    const ratio = Math.min(1, 2048 / Math.max(width, height))
    const frame = document.createElement('canvas')
    frame.width = Math.max(1, Math.round(width * ratio))
    frame.height = Math.max(1, Math.round(height * ratio))
    frame.getContext('2d')!.drawImage(image, 0, 0, frame.width, frame.height)
    resetFrame()
    source = frame
    recognize()
  }

  function capture() {
    const camera = video.value
    if (!live.value || !camera?.videoWidth || !camera.videoHeight) return
    // 与 video 的 object-fit:cover 对齐，保留两侧以便拍完后平移。
    snapshot(camera, camera.videoWidth, camera.videoHeight)
  }

  async function loadPhoto(event: Event) {
    const input = event.target as HTMLInputElement
    const file = input.files?.[0]
    input.value = ''
    if (!file) return
    stopCamera()
    if (file.size > 24 * 1024 * 1024) {
      error.value = '照片超过 24 MB，请缩小后再试。'
      return
    }
    const id = request
    busy.value = 'photo'
    const url = URL.createObjectURL(file)
    try {
      const image = new Image()
      image.src = url
      await image.decode()
      if (id !== request) return
      if (!image.naturalWidth || !image.naturalHeight || file.type === 'image/svg+xml') throw new Error()
      snapshot(image, image.naturalWidth, image.naturalHeight)
    } catch {
      if (id === request) error.value = '无法读取照片，请尝试 JPG、PNG 或 WebP 图片。'
    } finally {
      URL.revokeObjectURL(url)
      if (id === request) busy.value = ''
    }
  }

  function rotate() {
    rotation++
    const previousX = x
    x = -y
    y = previousX
    corrections.value = [6, 3, 0, 7, 4, 1, 8, 5, 2].map(i => corrections.value[i])
    recognize()
  }

  function beginPan(e: PointerEvent) {
    if (e.isPrimary && !e.button && source) {
      canvas.value!.setPointerCapture(e.pointerId)
      pointer = e
    }
  }

  function pan(e: PointerEvent) {
    if (!pointer || pointer.pointerId !== e.pointerId || !canvas.value) return
    const ratio = frameSize / canvas.value.clientWidth
    x += (e.clientX - pointer.clientX) * ratio
    y += (e.clientY - pointer.clientY) * ratio
    pointer = e
    queueRecognition()
  }

  function endPan() { pointer = undefined }
  function onHidden() { if (document.hidden && (stream || busy.value === 'camera')) stopCamera() }
  watch(zoom, (value, old) => {
    x *= value / old
    y *= value / old
    queueRecognition()
  }, { flush: 'sync' })
  onMounted(() => document.addEventListener('visibilitychange', onHidden))
  onBeforeUnmount(() => {
    document.removeEventListener('visibilitychange', onHidden)
    stopCamera()
    resetFrame()
  })

  return {
    zoom, busy, live, reviewing, readings, corrections, error, flush,
    openCamera, stopCamera, capture, loadPhoto, resetFrame, rotate, beginPan, pan, endPan,
  }
}
