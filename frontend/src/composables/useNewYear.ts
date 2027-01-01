import { computed, onMounted, onUnmounted, ref, watch } from 'vue'

// 丁未年正月初一。倒数、首页提示和独立页都使用同一个北京时间。
export const SPRING_FESTIVAL_ISO = '2027-02-06T00:00:00+08:00'
export const NEW_YEAR = Date.parse(SPRING_FESTIVAL_ISO)
export const festivalDate = new Intl.DateTimeFormat('zh-CN', {
  timeZone: 'Asia/Shanghai', month: 'long', day: 'numeric',
}).format(NEW_YEAR)
const DAY = 86_400_000

export function countdown(now: number) {
  const seconds = Math.max(0, Math.ceil((NEW_YEAR - now) / 1000))
  const days = Math.floor(seconds / 86400)
  const parts = [
    ...(days ? [{ unit: '天', value: days }] : []),
    { unit: '时', value: Math.floor(seconds / 3600) % 24 },
    { unit: '分', value: Math.floor(seconds / 60) % 60 },
    { unit: '秒', value: seconds % 60 },
  ].map(part => ({ ...part, digits: String(part.value).padStart(2, '0') }))
  const compact = (days ? days + '天 ' : '') + parts.slice(-3).map(part => part.digits).join(':')
  return { seconds, parts, compact, showOnHome: now < NEW_YEAR + DAY }
}

export function useNewYear(visible: () => boolean = () => true) {
  const now = ref(Date.now())
  let timer: number | undefined
  function update() {
    window.clearTimeout(timer)
    if (document.hidden || !visible()) return
    now.value = Date.now()
    // 直接对齐下一整秒，后台挂起或休眠后不累积误差。初一只需等待首页入口到期。
    const delay = now.value < NEW_YEAR ? 1000 - now.value % 1000 : NEW_YEAR + DAY - now.value
    if (delay > 0) timer = window.setTimeout(update, delay)
  }
  watch(visible, update)
  onMounted(() => {
    update()
    document.addEventListener('visibilitychange', update)
    window.addEventListener('pageshow', update)
  })
  onUnmounted(() => {
    window.clearTimeout(timer)
    document.removeEventListener('visibilitychange', update)
    window.removeEventListener('pageshow', update)
  })
  return computed(() => countdown(now.value))
}
