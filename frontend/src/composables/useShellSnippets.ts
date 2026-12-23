/** 终端快捷命令片段管理（内置运维命令 + 后端数据库持久化云同步，兼容旧版 localStorage 自动迁移）。 */
import { computed, ref } from 'vue'

import {
  createShellSnippet,
  deleteShellSnippet,
  fetchShellSnippets,
  updateShellSnippet,
  type ShellSnippetRecord,
} from '../api/shell'

export interface ShellSnippet {
  id: string
  dbId?: number
  name: string
  command: string
  category: 'builtin' | 'custom'
  description?: string
}

const LEGACY_STORAGE_KEY = 'qingci_shell_snippets_v1'
const MIGRATED_KEY = 'qingci_shell_snippets_migrated_v2'

const BUILTIN_SNIPPETS: ShellSnippet[] = [
  {
    id: 'sys-overview',
    name: '系统负载与内存',
    command: 'uname -a && uptime && free -h && df -h',
    category: 'builtin',
    description: '快速查看内核、负载、内存与磁盘占用',
  },
  {
    id: 'docker-ps',
    name: 'Docker 容器状态',
    command: 'docker ps --format "table {{.Names}}\\t{{.Status}}\\t{{.Ports}}"',
    category: 'builtin',
    description: '查看运行中的容器与端口映射',
  },
  {
    id: 'nginx-reload',
    name: 'Nginx 测试并重载',
    command: 'nginx -t && nginx -s reload',
    category: 'builtin',
    description: '检查配置语法无误后平滑重载',
  },
  {
    id: 'listen-ports',
    name: '监听端口检查',
    command: 'ss -tulpn',
    category: 'builtin',
    description: '列出当前 TCP/UDP 监听端口及进程',
  },
  {
    id: 'disk-top',
    name: '当前目录体积排行',
    command: 'du -sh * .[!.]* 2>/dev/null | sort -hr | head -n 15',
    category: 'builtin',
    description: '定位大文件或大目录',
  },
  {
    id: 'journal-err',
    name: '最近系统错误日志',
    command: 'journalctl -p err -n 50 --no-pager',
    category: 'builtin',
    description: '查看 systemd 最近 50 条错误日志',
  },
]

const customSnippets = ref<ShellSnippet[]>([])
const syncing = ref(false)
const synced = ref(false)

function fromRecord(rec: ShellSnippetRecord): ShellSnippet {
  return {
    id: `db-${rec.id}`,
    dbId: rec.id,
    name: rec.name,
    command: rec.command,
    category: 'custom',
    description: rec.category && rec.category !== '自定义' ? rec.category : '',
  }
}

function readLegacyLocal(): Array<{ name: string; command: string; description?: string }> {
  try {
    const raw = window.localStorage.getItem(LEGACY_STORAGE_KEY)
    if (!raw) return []
    const parsed = JSON.parse(raw)
    if (!Array.isArray(parsed)) return []
    return parsed.filter(
      (item) => item && typeof item.name === 'string' && typeof item.command === 'string',
    )
  } catch {
    return []
  }
}

async function syncFromServer(force = false): Promise<void> {
  if (syncing.value || (synced.value && !force)) return
  syncing.value = true
  try {
    let remote = await fetchShellSnippets()
    // 首次升级时自动将旧版 localStorage 自定义命令平滑迁移入库
    if (!window.localStorage.getItem(MIGRATED_KEY)) {
      const legacy = readLegacyLocal()
      if (legacy.length > 0) {
        const existingKeys = new Set(remote.map((r) => `${r.name}\0${r.command}`))
        for (const item of legacy) {
          const key = `${item.name.trim()}\0${item.command.trim()}`
          if (!existingKeys.has(key)) {
            await createShellSnippet({
              name: item.name.trim(),
              command: item.command.trim(),
              category: item.description?.trim() || '自定义',
            })
          }
        }
        remote = await fetchShellSnippets()
      }
      try {
        window.localStorage.setItem(MIGRATED_KEY, '1')
      } catch {
        // ignore storage quota errors
      }
    }
    customSnippets.value = remote.map(fromRecord)
    synced.value = true
  } catch {
    // 网络或未登录时回退读取本地旧数据，不打断终端使用
    if (!synced.value) {
      customSnippets.value = readLegacyLocal().map((item, idx) => ({
        id: `local-${idx}`,
        name: item.name,
        command: item.command,
        category: 'custom',
        description: item.description ?? '',
      }))
    }
  } finally {
    syncing.value = false
  }
}

export function useShellSnippets() {
  const snippets = computed<ShellSnippet[]>(() => [...BUILTIN_SNIPPETS, ...customSnippets.value])

  async function addSnippet(input: {
    name: string
    command: string
    description?: string
  }): Promise<ShellSnippet> {
    const created = await createShellSnippet({
      name: input.name.trim(),
      command: input.command.trim(),
      category: input.description?.trim() || '自定义',
    })
    const mapped = fromRecord(created)
    customSnippets.value = [mapped, ...customSnippets.value]
    return mapped
  }

  async function updateSnippet(
    id: string,
    patch: { name: string; command: string; description?: string },
  ): Promise<void> {
    const existing = customSnippets.value.find((item) => item.id === id)
    if (!existing?.dbId) return
    const updated = await updateShellSnippet(existing.dbId, {
      name: patch.name.trim(),
      command: patch.command.trim(),
      category: patch.description?.trim() || '自定义',
    })
    const mapped = fromRecord(updated)
    customSnippets.value = customSnippets.value.map((item) => (item.id === id ? mapped : item))
  }

  async function removeSnippet(id: string): Promise<void> {
    const existing = customSnippets.value.find((item) => item.id === id)
    if (existing?.dbId) {
      await deleteShellSnippet(existing.dbId)
    }
    customSnippets.value = customSnippets.value.filter((item) => item.id !== id)
  }

  return {
    snippets,
    customSnippets,
    syncing,
    syncFromServer,
    addSnippet,
    updateSnippet,
    removeSnippet,
  }
}
