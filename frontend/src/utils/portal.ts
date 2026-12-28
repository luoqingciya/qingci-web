export const cubePage = { name: '三阶魔方复原', url: '/cube' }

const cubeCard = {
  ...cubePage,
  id: 'cube',
  category: '实用工具',
  description: '拍照识别或手动填色，跟随动画逐步复原。',
  visibility: 'public',
  open_in_new_tab: false,
  health_check_url: '',
  health_status: 'unknown',
  health_latency_ms: null,
} as const

// 保留管理员配置的分类、排序和打开方式，其他域名上的同名路径仍是独立服务。
export function isCubeLink(url: string, homeOrigin: string) {
  try {
    const target = new URL(url, homeOrigin)
    return target.origin === homeOrigin && (target.pathname === cubePage.url || target.pathname === cubePage.url + '/')
  } catch {
    return false
  }
}

export function directoryItems<T extends { url: string }>(services: T[], tools: boolean, homeOrigin: string) {
  if (!tools) return services.filter(item => !isCubeLink(item.url, homeOrigin))
  if (services.some(item => isCubeLink(item.url, homeOrigin))) return services
  return [...services, cubeCard]
}
