import { computed, onScopeDispose, reactive, ref, watch, type Ref } from 'vue'
import {
  clearSshFingerprint, createSshHost, deleteSshHost, fetchSshHosts, pinSshFingerprint, updateSshHost,
  type SshAuthType, type SshHost,
} from '../../api/shell'
import { useDialog } from '../../composables/useDialog'
import { useToast } from '../../composables/useToast'
import type { ConnectSnapshot } from './shellConnection'

function groupOf(host: SshHost) {
  return host.group_name?.trim() || '默认'
}

function fields(host?: SshHost) {
  return {
    name: host?.name ?? '',
    group_name: host ? groupOf(host) : '默认',
    host: host?.host ?? '',
    port: host?.port ?? 22,
    username: host?.username ?? 'root',
    auth_type: host?.auth_type ?? 'password' as SshAuthType,
    secret: '',
    passphrase: '',
  }
}

export function useShellHosts(configOpen: Ref<boolean>) {
  const toast = useToast()
  const dialog = useDialog()
  const hosts = ref<SshHost[]>([])
  const hostSearch = ref('')
  const activeHostGroup = ref('全部')
  const hostError = ref('')
  const loadingHosts = ref(true)
  const savingHost = ref(false)
  const deletingHostId = ref<number | null>(null)
  const resettingFingerprint = ref(false)
  const selectedHostId = ref<number | null>(null)
  const selectedHost = computed(() => hosts.value.find(h => h.id === selectedHostId.value) ?? null)
  const form = reactive(fields())
  const formDirty = ref(false)
  let revision = 0
  let loadSequence = 0
  let disposed = false

  onScopeDispose(() => {
    disposed = true
    loadSequence++
  })

  watch(form, () => {
    revision++
    formDirty.value = true
  }, { flush: 'sync' })

  const hostGroups = computed(() => [
    '全部', ...Array.from(new Set(hosts.value.map(groupOf))).sort((a, b) => a.localeCompare(b, 'zh-CN')),
  ])
  const visibleHosts = computed(() => {
    const query = hostSearch.value.trim().toLowerCase()
    return hosts.value.filter((item) => {
      const group = groupOf(item)
      if (activeHostGroup.value !== '全部' && group !== activeHostGroup.value) return false
      return !query || [item.name, group, `${item.username}@${item.host}:${item.port}`].some((value) =>
        value.toLowerCase().includes(query),
      )
    })
  })

  async function loadHosts(silent = false) {
    if (disposed) return
    const request = ++loadSequence
    if (!silent && !hosts.value.length) loadingHosts.value = true
    try {
      const list = await fetchSshHosts()
      if (request !== loadSequence) return
      hosts.value = list
      if (!hostGroups.value.includes(activeHostGroup.value)) activeHostGroup.value = '全部'
      hostError.value = ''
    } catch (err) {
      if (request === loadSequence) hostError.value = err instanceof Error ? err.message : '加载主机列表失败'
    } finally {
      if (request === loadSequence) loadingHosts.value = false
    }
  }

  function applyHostToForm(host?: SshHost) {
    revision++
    selectedHostId.value = host?.id ?? null
    Object.assign(form, fields(host))
    formDirty.value = false
  }

  async function chooseHost(item?: SshHost, open = true) {
    if (formDirty.value && !await dialog.confirm({
      title: '放弃未保存的主机配置？',
      message: '当前表单有未保存的修改，切换后将丢失。',
      confirmText: '继续切换',
      cancelText: '留在此处',
    })) return false
    if (disposed) return false
    applyHostToForm(item)
    if (open) configOpen.value = true
    return true
  }

  function connectionFromForm(): ConnectSnapshot | null {
    const host = form.host.trim()
    const username = form.username.trim()
    const port = form.port
    if (!Number.isInteger(port) || port < 1 || port > 65535) {
      toast.error('端口应为 1 至 65535 的整数')
      return null
    }
    if (!host || !username) {
      toast.error('请填写主机地址和用户名')
      return null
    }
    return {
      host_id: selectedHostId.value,
      label: form.name.trim() || `${username}@${host}`,
      host, username, port, auth_type: form.auth_type,
      password: form.auth_type === 'password' && form.secret ? form.secret : undefined,
      private_key: form.auth_type === 'key' && form.secret ? form.secret : undefined,
      passphrase: form.auth_type === 'key' && form.passphrase ? form.passphrase : undefined,
    }
  }

  async function saveBookmark() {
    if (savingHost.value) return
    const target = connectionFromForm()
    if (!target) return
    const original = revision
    const { host, username, auth_type, port, host_id, label, password, private_key, passphrase } = target
    const payload = { name: label, group_name: form.group_name.trim() || '默认', host, username, auth_type, port }
    const secret = password ?? private_key
    savingHost.value = true
    try {
      const updated = host_id === null
        ? await createSshHost({ ...payload, secret: secret ?? null, passphrase: passphrase ?? null })
        : await updateSshHost(host_id, { ...payload, secret, passphrase })
      await loadHosts(true)
      if (revision === original) applyHostToForm(updated)
      toast.success(host_id === null ? '已保存为常用主机' : '已更新主机书签')
    } catch (err) {
      toast.error(err instanceof Error ? err.message : '保存失败')
    } finally {
      savingHost.value = false
    }
  }

  async function removeBookmark(item: SshHost) {
    if (deletingHostId.value !== null) return
    if (!await dialog.confirm({
      title: `删除主机「${item.name}」？`,
      message: '仅删除后台保存的连接配置，不影响远程服务器。',
      tone: 'danger',
      confirmText: '删除',
    }) || disposed) return
    deletingHostId.value = item.id
    try {
      await deleteSshHost(item.id)
      if (selectedHostId.value === item.id) applyHostToForm()
      await loadHosts(true)
      toast.success('已删除主机')
    } catch (err) {
      toast.error(err instanceof Error ? err.message : '删除失败')
    } finally {
      deletingHostId.value = null
    }
  }

  async function resetFingerprint() {
    const target = selectedHost.value
    if (!target?.host_key_fingerprint || resettingFingerprint.value) return
    if (!await dialog.confirm({
      title: `重置「${target.name}」的主机指纹？`,
      message: '仅在目标服务器重装系统或更换 SSH 主机密钥后操作，下次连接将重新记录指纹。',
      tone: 'danger',
      confirmText: '重置指纹',
    }) || disposed) return
    resettingFingerprint.value = true
    try {
      await clearSshFingerprint(target.id)
      await loadHosts(true)
      toast.success('已清除主机指纹')
    } catch (err) {
      toast.error(err instanceof Error ? err.message : '重置失败')
    } finally {
      resettingFingerprint.value = false
    }
  }

  function pinFingerprint(hostId: number, fingerprint: string) {
    void pinSshFingerprint(hostId, fingerprint).then(() => loadHosts(true)).catch(() => {})
  }

  const sidebar = {
    hosts, hostSearch, activeHostGroup, hostError, loadingHosts, savingHost, deletingHostId,
    selectedHostId, hostGroups, visibleHosts, loadHosts, chooseHost, resetForm: () => chooseHost(),
    removeBookmark,
  }
  return {
    sidebar, hosts, savingHost, resettingFingerprint, selectedHostId, selectedHost,
    formDirty, form, loadHosts, connectionFromForm, chooseHost, saveBookmark,
    resetFingerprint, pinFingerprint,
  }
}
