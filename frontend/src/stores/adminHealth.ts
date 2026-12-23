import { computed, ref } from 'vue'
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
  const server = ref<ServerStatus>()
  const services = ref<PortalItem[]>()
  const proxies = ref<ProxyRule[]>()
  const backups = ref<BackupRecord[]>()
  const history = ref<OpsAlertHistoryItem[]>()
  const failed = ref(false)
  const loading = ref(false)
  let last = 0
  let owner: number | undefined
  let request: Promise<void> | undefined
  function refresh(force = false) {
    if (owner !== auth.user?.id) {
      owner = auth.user?.id
      last = 0
      request = undefined
      server.value = services.value = proxies.value = backups.value = history.value = undefined
    }
    if (request || !owner || (!force && Date.now() - last < 60000)) return request
    loading.value = true
    const id = owner
    request = Promise.allSettled([
      fetchServerStatus(), fetchAdminPortalItems(), fetchProxyRules(), fetchBackupStatus(), fetchAlertHistory(),
    ]).then(([s, p, r, b, h]) => {
      if (owner !== id || auth.user?.id !== id) return
      server.value = s.status === 'fulfilled' ? s.value : undefined
      services.value = p.status === 'fulfilled' ? p.value.filter(i => i.enabled) : undefined
      proxies.value = r.status === 'fulfilled' ? r.value.filter(i => i.enabled) : undefined
      backups.value = b.status === 'fulfilled' ? b.value.records.slice(0, 5) : undefined
      history.value = h.status === 'fulfilled' ? h.value.items : undefined
      failed.value = [s,p,r,b,h].some(i => i.status === 'rejected')
      last = Date.now()
    }).finally(() => {
      if (owner === id) { request = undefined; loading.value = false }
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
  return { refresh, loading, failed, server, services, backups, proxies, history, notices }
})
