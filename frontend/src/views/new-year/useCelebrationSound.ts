import { onMounted, onUnmounted, ref } from 'vue'

// 只在首次开声时合成两段短音效。低频冲击快速衰减，烟花的碎响稍晚抵达。
function synthesize(ctx: AudioContext, firework: boolean) {
  const rate = 24000
  const duration = firework ? .88 : .18
  const buffer = ctx.createBuffer(1, rate * duration, rate)
  const samples = buffer.getChannelData(0)
  let rumble = 0
  let spark = 0
  for (let i = 0; i < samples.length; i++) {
    const t = i / rate
    const noise = 2 * Math.random() - 1
    const impact = Math.sin(2 * Math.PI * (55 * t + 2.6 * (1 - Math.exp(-t * 34))))
    const edge = Math.min(1, t * 350, (duration - t) * 60)
    rumble += (noise - rumble) * .085
    if (firework && t > .09 && Math.random() < 36 / rate) spark = .055 * (1 - t)
    spark *= .992
    samples[i] = edge * (
      .2 * impact * Math.exp(-t * (firework ? 15 : 29))
      + (firework ? .54 * rumble * Math.exp(-t * 5) : 0)
      + noise * (spark + .06 * Math.exp(-t * 100))
    )
  }
  return buffer
}

export function useCelebrationSound() {
  const soundAvailable = typeof AudioContext === 'function'
  const soundOn = ref(false)
  let context: AudioContext | undefined
  let boom: AudioBuffer
  let beat: AudioBuffer
  let nextBurst = 0
  const active = new Set<AudioBufferSourceNode>()

  function stop() {
    for (const source of active) source.stop()
    active.clear()
    nextBurst = 0
  }

  function mute() {
    soundOn.value = false
    stop()
    void context?.close().catch(() => {})
    context = undefined
  }

  function play(buffer: AudioBuffer, volume: number, speed: number) {
    if (!context || context.state !== 'running' || document.hidden) return
    const source = context.createBufferSource()
    const gain = context.createGain()
    gain.gain.value = volume
    source.buffer = buffer
    source.playbackRate.value = speed
    source.connect(gain).connect(context.destination)
    source.onended = () => {
      active.delete(source)
      source.disconnect()
      gain.disconnect()
    }
    active.add(source)
    source.start()
  }

  function burst(strength = 1) {
    if (!context || context.state !== 'running' || document.hidden || context.currentTime < nextBurst) return
    if (!Number.isFinite(strength) || strength <= 0) return
    nextBurst = context.currentTime + .14
    play(boom, Math.min(1, strength), .9 + Math.random() * .22)
  }

  function tick(seconds: number) {
    if (!context || !Number.isInteger(seconds) || seconds > 10 || seconds < 0) return
    if (seconds === 0) {
      nextBurst = context.currentTime + .25
      play(boom, 1, .74)
    } else play(beat, .65 + (10 - seconds) * .03, 1)
  }

  async function syncSound(preview = false) {
    const ctx = context
    if (!ctx) return
    try {
      if (document.hidden) {
        stop()
        await ctx.suspend()
      } else {
        await ctx.resume()
        if (preview && context === ctx) play(beat, .8, 1)
      }
    } catch {
      if (context === ctx) mute()
    }
  }

  function toggleSound() {
    if (!soundAvailable || soundOn.value) return mute()
    try {
      context = new AudioContext()
      boom ??= synthesize(context, true)
      beat ??= synthesize(context, false)
      soundOn.value = true
      void syncSound(true)
    } catch { mute() }
  }

  const visibilityChanged = () => void syncSound()
  onMounted(() => document.addEventListener('visibilitychange', visibilityChanged))
  onUnmounted(() => {
    document.removeEventListener('visibilitychange', visibilityChanged)
    mute()
  })
  return { soundOn, soundAvailable, toggleSound, burst, tick }
}
