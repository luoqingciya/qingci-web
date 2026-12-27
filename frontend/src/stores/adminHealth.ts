import { computed, ref, shallowRef, watch } from 'vue'
import { defineStore } from 'pinia'
import { fetchBackupStatus, type BackupRecord } from '../api/backup'
import { fetchAlertHistory, type OpsAlertHistoryItem } from '../api/ops'
import { fetchAdminPortalItems, type PortalItem } from '../api/platform'
import { fetchProxyRules, type ProxyRule } from '../api/ssl'
import { fetchServerStatus, type ServerStatus } from '../api/system'
import { serverAlerts } from '../utils/serverAlerts'
import { useAuthStore } from './auth'

export const useAdminHealth = defineStore('admin-health', () => {
  const auth = useAuthStore()
  const server = shallowRef<ServerStatus>()
  const services = shallowRef<PortalItem[]>()
  const proxies = shallowRef<ProxyRule[]>()
  const backups = shallowRef<BackupRecord[]>()
  const history = shallowRef<OpsAlertHistoryItem[]>()
  const failed = ref(false)
  const loading = ref(false)
  let last = 0
  let request: Promise<void> | undefined
  let statusRequest: Promise<ServerStatus> | undefined
  let session = new AbortController()

  // 同一账号重新登录时 ID 相同，用独立的会话标记丢弃上一次的请求。
  watch(() => auth.user?.id, () => {
    session.abort()
    session = new AbortController()
    request = statusRequest = undefined
    last = 0
    loading.value = failed.value = false
    server.value = services.value = proxies.value = backups.value = history.value = undefined
  }, { flush: 'sync' })

  // 服务器页面和通知栏共享正在采集的样本，完成后下一次刷新仍获取实时数据。
  function readServer() {
    const { signal } = session
    return statusRequest ??= fetchServerStatus(signal).finally(() => {
      if (!signal.aborted) statusRequest = undefined
    })
  }

  function refresh(force = false) {
    if (request || !auth.user || (!force && last && Date.now() - last < 60000)) return request
    loading.value = true
    const { signal } = session
    request = Promise.allSettled([
      readServer(), fetchAdminPortalItems(signal), fetchProxyRules(signal), fetchBackupStatus(signal), fetchAlertHistory(1, 15, signal),
    ]).then(([s, p, r, b, h]) => {
      if (signal.aborted) return
      server.value = s.status === 'fulfilled' ? s.value : undefined
      services.value = p.status === 'fulfilled' ? p.value.filter(i => i.enabled) : undefined
      proxies.value = r.status === 'fulfilled' ? r.value.filter(i => i.enabled) : undefined
      backups.value = b.status === 'fulfilled' ? b.value.records.slice(0, 5) : undefined
      history.value = h.status === 'fulfilled' ? h.value.items : undefined
      failed.value = [s,p,r,b,h].some(i => i.status === 'rejected')
      last = Date.now()
    }).finally(() => {
      if (!signal.aborted) { request = undefined; loading.value = false }
    })
    return request
  }
  const notices = computed(() => {
    const items: { id: string; text: string; path: string; date?: string | null }[] = []
    for (const a of server.value ? serverAlerts(server.value) : []) {
      items.push({ id: 'server-' + a.message.replace(/[\d.]+%$/, ''), text: a.message, path: a.path })
    }
    for (const s of services.value ?? []) {
      if (s.health_status === 'down') items.push({ id: 'service-' + s.id, text: '服务离线 · ' + s.name, path: '/portal' })
    }
    for (const p of proxies.value ?? []) {
      if (p.health_status === 'down') items.push({ id: 'proxy-' + p.id, text: '代理异常 · ' + p.domain, path: '/certs?tab=proxy&domain=' + encodeURIComponent(p.domain) })
    }
    const b = backups.value?.[0]
    if (b?.status === 'failed') items.push({ id: 'backup-' + b.id, text: '最近一次备份失败', path: '/backup', date: b.created_at })
    for (const h of history.value ?? []) items.push({ id: 'event-' + h.id, text: h.subject, path: '/ops', date: h.created_at })
    return items
  })
  return { refresh, readServer, loading, failed, server, services, backups, proxies, history, notices }
})
