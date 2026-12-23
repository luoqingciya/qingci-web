<script setup lang="ts">
/**
 * 终端配套 SFTP 文件管理器（复用 Rust 网关同一 SSH 会话，支持浏览/上传/下载/拖拽上传/新建目录/重命名/删除）。
 */
import { computed, ref, watch } from 'vue'

import { useDialog } from '../../composables/useDialog'
import { useToast } from '../../composables/useToast'

export interface SftpEntry {
  name: string
  path: string
  is_dir: boolean
  is_symlink: boolean
  size: number
  permissions: string
  mode_octal?: number
  modified: number | null
}

export interface SftpClientApi {
  list: (path: string) => Promise<{ path: string; entries: SftpEntry[] }>
  mkdir: (path: string) => Promise<void>
  rename: (oldPath: string, newPath: string) => Promise<void>
  remove: (path: string, isDir: boolean) => Promise<void>
  download: (path: string, onProgress?: (loaded: number, total: number) => void) => Promise<{ name: string; blob: Blob }>
  downloadArchive: (path: string, onProgress?: (loaded: number, total: number) => void) => Promise<{ name: string; blob: Blob }>
  upload: (dirPath: string, file: File, onProgress?: (loaded: number, total: number) => void) => Promise<void>
  readText: (path: string) => Promise<{ path: string; content: string; size: number; mode_octal: number }>
  writeText: (path: string, content: string) => Promise<void>
  chmod: (path: string, mode: number) => Promise<void>
}

const props = defineProps<{
  connected: boolean
  api: SftpClientApi | null
}>()

const emit = defineEmits<{
  insertPath: [quotedPath: string]
  close: []
}>()

const toast = useToast()
const dialog = useDialog()

const currentPath = ref('.')
const pathInput = ref('.')
const entries = ref<SftpEntry[]>([])
const filterText = ref('')
const showHidden = ref(
  (() => {
    try {
      return window.localStorage.getItem('qingci_sftp_show_hidden') !== '0'
    } catch {
      return true
    }
  })(),
)
const BUILTIN_PATHS = ['/', '/etc/nginx', '/data', '/var/log']
const BOOKMARKS_KEY = 'qingci_sftp_bookmarks_v1'
const customBookmarks = ref<string[]>(
  (() => {
    try {
      const raw = window.localStorage.getItem(BOOKMARKS_KEY)
      const parsed = raw ? JSON.parse(raw) : []
      return Array.isArray(parsed) ? parsed.filter((x): x is string => typeof x === 'string') : []
    } catch {
      return []
    }
  })(),
)

const quickPaths = computed(() => {
  const seen = new Set<string>()
  const out: string[] = []
  for (const p of [...BUILTIN_PATHS, ...customBookmarks.value]) {
    if (!seen.has(p)) {
      seen.add(p)
      out.push(p)
    }
  }
  return out
})

const isCurrentBookmarked = computed(() =>
  customBookmarks.value.includes(currentPath.value) || BUILTIN_PATHS.includes(currentPath.value),
)

function toggleShowHidden(): void {
  try {
    window.localStorage.setItem('qingci_sftp_show_hidden', showHidden.value ? '1' : '0')
  } catch {
    // ignore
  }
}

function toggleBookmarkCurrent(): void {
  const target = currentPath.value.trim()
  if (!target || target === '.' || BUILTIN_PATHS.includes(target)) return
  if (customBookmarks.value.includes(target)) {
    customBookmarks.value = customBookmarks.value.filter((p) => p !== target)
    toast.success(`已取消收藏：${target}`)
  } else {
    customBookmarks.value = [...customBookmarks.value, target]
    toast.success(`已收藏常用路径：${target}`)
  }
  try {
    window.localStorage.setItem(BOOKMARKS_KEY, JSON.stringify(customBookmarks.value))
  } catch {
    // ignore
  }
}

const loading = ref(false)
const error = ref('')
const dragOver = ref(false)
const transferText = ref('')
const fileInputRef = ref<HTMLInputElement | null>(null)

const filteredEntries = computed(() => {
  const kw = filterText.value.trim().toLowerCase()
  return entries.value.filter((item) => {
    if (!showHidden.value && item.name.startsWith('.')) return false
    if (!kw) return true
    return item.name.toLowerCase().includes(kw)
  })
})

function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`
}

function formatMtime(ts: number | null): string {
  if (!ts) return '—'
  const d = new Date(ts * 1000)
  return d.toLocaleString('zh-CN', {
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
    hour12: false,
  })
}

function joinPath(base: string, name: string): string {
  const trimmed = base.replace(/\/+$/, '')
  return trimmed ? `${trimmed}/${name}` : `/${name}`
}

function parentPath(p: string): string {
  const trimmed = p.replace(/\/+$/, '')
  if (!trimmed || trimmed === '/') return '/'
  const idx = trimmed.lastIndexOf('/')
  return idx <= 0 ? '/' : trimmed.slice(0, idx)
}

function shellQuote(p: string): string {
  return `'${p.replace(/'/g, "'\\''")}'`
}

async function navigate(target: string): Promise<void> {
  if (!props.connected || !props.api) return
  loading.value = true
  error.value = ''
  try {
    const res = await props.api.list(target)
    currentPath.value = res.path
    pathInput.value = res.path
    entries.value = res.entries
  } catch (err) {
    error.value = err instanceof Error ? err.message : '读取目录失败'
  } finally {
    loading.value = false
  }
}

async function handleMkdir(): Promise<void> {
  if (!props.api || !props.connected) return
  const name = await dialog.promptOne({
    title: '新建远程目录',
    label: `在 ${currentPath.value} 下创建`,
    placeholder: '目录名称',
    confirmText: '创建',
  })
  if (!name?.trim()) return
  try {
    await props.api.mkdir(joinPath(currentPath.value, name.trim()))
    toast.success('目录已创建')
    await navigate(currentPath.value)
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '创建目录失败')
  }
}

async function handleRename(entry: SftpEntry): Promise<void> {
  if (!props.api || !props.connected) return
  const nextName = await dialog.promptOne({
    title: '重命名',
    label: '新名称',
    value: entry.name,
    confirmText: '确定',
  })
  if (!nextName?.trim() || nextName.trim() === entry.name) return
  try {
    await props.api.rename(entry.path, joinPath(currentPath.value, nextName.trim()))
    toast.success('已重命名')
    await navigate(currentPath.value)
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '重命名失败')
  }
}

async function handleDelete(entry: SftpEntry): Promise<void> {
  if (!props.api || !props.connected) return
  const ok = await dialog.confirm({
    title: `删除${entry.is_dir ? '目录' : '文件'}「${entry.name}」？`,
    message: entry.is_dir ? '仅支持删除空目录。' : `将永久删除远程文件 ${entry.path}`,
    tone: 'danger',
    confirmText: '删除',
  })
  if (!ok) return
  try {
    await props.api.remove(entry.path, entry.is_dir)
    toast.success('已删除')
    await navigate(currentPath.value)
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '删除失败')
  }
}

async function handleDownload(entry: SftpEntry): Promise<void> {
  if (!props.api || !props.connected) return
  transferText.value = entry.is_dir ? `打包目录：${entry.name}.tar.gz` : `下载中：${entry.name}`
  try {
    const res = entry.is_dir
      ? await props.api.downloadArchive(entry.path, (loaded, total) => {
          const pct = total > 0 ? Math.min(100, Math.round((loaded / total) * 100)) : 100
          transferText.value = `下载归档 ${entry.name}.tar.gz (${pct}%)`
        })
      : await props.api.download(entry.path, (loaded, total) => {
          const pct = total > 0 ? Math.min(100, Math.round((loaded / total) * 100)) : 100
          transferText.value = `下载 ${entry.name} (${pct}%)`
        })
    const url = URL.createObjectURL(res.blob)
    const a = document.createElement('a')
    a.href = url
    a.download = res.name
    document.body.appendChild(a)
    a.click()
    a.remove()
    URL.revokeObjectURL(url)
    toast.success(`下载完成：${res.name}`)
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '下载失败')
  } finally {
    transferText.value = ''
  }
}

// ---------------- 在线文本编辑 ----------------
const editorDialogRef = ref<HTMLDialogElement | null>(null)
const editorPath = ref('')
const editorContent = ref('')
const editorOriginal = ref('')
const editorLoading = ref(false)
const editorSaving = ref(false)
const editorDirty = computed(() => editorContent.value !== editorOriginal.value)
const editorLineCount = computed(() => (editorContent.value ? editorContent.value.split('\n').length : 0))

async function handleEditFile(entry: SftpEntry): Promise<void> {
  if (!props.api || !props.connected || entry.is_dir) return
  if (entry.size > 512 * 1024) {
    toast.error('文件大于 512 KB，请下载后本地编辑')
    return
  }
  editorPath.value = entry.path
  editorContent.value = ''
  editorOriginal.value = ''
  editorLoading.value = true
  editorDialogRef.value?.showModal()
  try {
    const res = await props.api.readText(entry.path)
    editorContent.value = res.content
    editorOriginal.value = res.content
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '打开文件失败')
    editorDialogRef.value?.close()
  } finally {
    editorLoading.value = false
  }
}

async function saveEditorFile(): Promise<void> {
  if (!props.api || !props.connected || editorSaving.value) return
  editorSaving.value = true
  try {
    await props.api.writeText(editorPath.value, editorContent.value)
    editorOriginal.value = editorContent.value
    toast.success(`已保存：${editorPath.value}`)
    await navigate(currentPath.value)
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '保存文件失败')
  } finally {
    editorSaving.value = false
  }
}

function closeEditorDialog(): void {
  editorDialogRef.value?.close()
}

function onEditorKeydown(event: KeyboardEvent): void {
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 's') {
    event.preventDefault()
    void saveEditorFile()
  }
}

// ---------------- chmod 权限修改 ----------------
const chmodDialogRef = ref<HTMLDialogElement | null>(null)
const chmodTarget = ref<SftpEntry | null>(null)
const chmodOctal = ref('0644')
const chmodSaving = ref(false)

function parseOctalMode(raw: string): number | null {
  const cleaned = raw.trim()
  if (!/^[0-7]{3,4}$/.test(cleaned)) return null
  return Number.parseInt(cleaned, 8)
}

function hasPermBit(bit: number): boolean {
  const mode = parseOctalMode(chmodOctal.value) ?? 0
  return (mode & bit) !== 0
}

function togglePermBit(bit: number): void {
  const mode = parseOctalMode(chmodOctal.value) ?? 0
  const next = (mode ^ bit) & 0o7777
  chmodOctal.value = next.toString(8).padStart(4, '0')
}

function openChmodDialog(entry: SftpEntry): void {
  chmodTarget.value = entry
  const m = entry.mode_octal ?? (entry.is_dir ? 0o755 : 0o644)
  chmodOctal.value = m.toString(8).padStart(4, '0')
  chmodDialogRef.value?.showModal()
}

async function submitChmod(): Promise<void> {
  if (!props.api || !props.connected || !chmodTarget.value) return
  const parsed = parseOctalMode(chmodOctal.value)
  if (parsed === null) {
    toast.error('请输入有效的 3~4 位八进制权限（如 0644 或 0755）')
    return
  }
  chmodSaving.value = true
  try {
    await props.api.chmod(chmodTarget.value.path, parsed)
    toast.success(`权限已更新为 ${chmodOctal.value}`)
    chmodDialogRef.value?.close()
    await navigate(currentPath.value)
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '修改权限失败')
  } finally {
    chmodSaving.value = false
  }
}

async function uploadFiles(files: FileList | File[]): Promise<void> {
  if (!props.api || !props.connected) return
  for (const file of Array.from(files)) {
    if (file.size > 100 * 1024 * 1024) {
      toast.error(`${file.name} 超过 100 MB 上传上限`)
      continue
    }
    transferText.value = `上传中：${file.name}`
    try {
      await props.api.upload(currentPath.value, file, (loaded, total) => {
        const pct = total > 0 ? Math.min(100, Math.round((loaded / total) * 100)) : 100
        transferText.value = `上传 ${file.name} (${pct}%)`
      })
      toast.success(`已上传：${file.name}`)
    } catch (err) {
      toast.error(err instanceof Error ? err.message : `上传失败：${file.name}`)
    }
  }
  transferText.value = ''
  await navigate(currentPath.value)
}

function onFileChange(event: Event): void {
  const input = event.target as HTMLInputElement
  if (input.files?.length) {
    void uploadFiles(input.files)
  }
  input.value = ''
}

function onDrop(event: DragEvent): void {
  dragOver.value = false
  if (event.dataTransfer?.files?.length) {
    void uploadFiles(event.dataTransfer.files)
  }
}

watch(
  () => [props.connected, props.api] as const,
  ([isConn, api]) => {
    if (isConn && api) {
      void navigate('.')
    } else {
      entries.value = []
      error.value = ''
      transferText.value = ''
    }
  },
  { immediate: true },
)
</script>

<template>
  <aside
    class="sftp-panel"
    :class="{ 'is-dragover': dragOver }"
    aria-label="SFTP 文件管理器"
    @dragover.prevent="dragOver = true"
    @dragleave.prevent="dragOver = false"
    @drop.prevent="onDrop"
  >
    <div class="sftp-head">
      <strong>SFTP 文件</strong>
      <div class="sftp-head__actions">
        <button class="link" type="button" :disabled="!connected" @click="navigate('.')">主目录</button>
        <button class="link" type="button" :disabled="!connected" @click="navigate(parentPath(currentPath))">上级</button>
        <button class="link" type="button" :disabled="!connected || loading" @click="navigate(currentPath)">刷新</button>
        <button class="link" type="button" aria-label="关闭 SFTP 面板" @click="emit('close')">✕</button>
      </div>
    </div>

    <div v-if="!connected" class="sftp-empty">
      请先连接 SSH 终端后使用 SFTP 文件管理
    </div>

    <template v-else>
      <form class="sftp-path" @submit.prevent="navigate(pathInput)">
        <input v-model="pathInput" class="sftp-input mono" type="text" aria-label="远程目录路径" />
        <button class="button button--sm" type="submit">前往</button>
      </form>

      <div class="sftp-toolbar">
        <input v-model="filterText" class="sftp-input" type="search" placeholder="筛选当前目录…" aria-label="筛选文件" />
        <label class="sftp-hidden-toggle" title="显示或隐藏以 . 开头的隐藏文件">
          <input v-model="showHidden" type="checkbox" @change="toggleShowHidden" />
          <span>隐藏文件</span>
        </label>
        <button class="button button--sm" type="button" @click="handleMkdir">新建目录</button>
        <button class="button button--sm button--primary" type="button" @click="fileInputRef?.click()">上传</button>
        <input ref="fileInputRef" type="file" hidden multiple @change="onFileChange" />
      </div>

      <div class="sftp-bookmarks" aria-label="常用路径">
        <button
          v-for="bp in quickPaths"
          :key="bp"
          type="button"
          class="sftp-chip mono"
          :class="{ 'is-active': currentPath === bp }"
          @click="navigate(bp)"
        >
          {{ bp }}
        </button>
        <button
          v-if="currentPath && currentPath !== '.' && !BUILTIN_PATHS.includes(currentPath)"
          type="button"
          class="sftp-chip sftp-chip--star"
          :title="isCurrentBookmarked ? '取消收藏当前路径' : '收藏当前路径'"
          @click="toggleBookmarkCurrent"
        >
          {{ isCurrentBookmarked ? '★ 已藏' : '☆ 收藏' }}
        </button>
      </div>

      <p v-if="transferText" class="sftp-status">{{ transferText }}</p>
      <p v-if="error" class="sftp-error" role="alert">{{ error }}</p>

      <div v-if="loading && !entries.length" class="sftp-empty">加载目录中…</div>
      <div v-else-if="!filteredEntries.length" class="sftp-empty">目录为空（可拖拽文件到此处上传，单文件 ≤ 100 MB）</div>
      <ul v-else class="sftp-list">
        <li v-for="entry in filteredEntries" :key="entry.path" class="sftp-row">
          <button
            class="sftp-row__main"
            type="button"
            @click="entry.is_dir ? navigate(entry.path) : handleEditFile(entry)"
          >
            <span class="sftp-icon" aria-hidden="true">{{ entry.is_dir ? '📁' : entry.is_symlink ? '🔗' : '📄' }}</span>
            <span class="sftp-row__info">
              <span class="sftp-row__name mono">{{ entry.name }}</span>
              <span class="sftp-row__meta mono">
                {{ entry.permissions }} · {{ entry.is_dir ? '目录' : formatSize(entry.size) }} · {{ formatMtime(entry.modified) }}
              </span>
            </span>
          </button>
          <div class="sftp-row__ops">
            <button class="link" type="button" title="插入路径到终端" @click="emit('insertPath', shellQuote(entry.path))">引</button>
            <button v-if="!entry.is_dir" class="link" type="button" title="在线编辑文本文件 (≤512KB)" @click="handleEditFile(entry)">编</button>
            <button class="link" type="button" :title="entry.is_dir ? '打包为 .tar.gz 下载' : '下载文件'" @click="handleDownload(entry)">
              {{ entry.is_dir ? '包' : '下' }}
            </button>
            <button class="link" type="button" title="修改 chmod 权限" @click="openChmodDialog(entry)">权</button>
            <button class="link" type="button" title="重命名" @click="handleRename(entry)">改</button>
            <button class="link link--danger" type="button" title="删除" @click="handleDelete(entry)">删</button>
          </div>
        </li>
      </ul>
    </template>

    <!-- 在线文本编辑器 -->
    <dialog ref="editorDialogRef" class="sftp-dialog sftp-dialog--editor">
      <div class="sftp-dialog__head">
        <div>
          <strong class="mono">{{ editorPath }}</strong>
          <span v-if="editorDirty" class="dirty-dot">● 未保存</span>
          <span class="muted dialog-meta">{{ editorLineCount }} 行 · Ctrl+S 保存</span>
        </div>
        <button class="link" type="button" @click="closeEditorDialog">✕</button>
      </div>
      <div v-if="editorLoading" class="sftp-empty">读取远程文件内容…</div>
      <textarea
        v-else
        v-model="editorContent"
        class="sftp-editor mono"
        spellcheck="false"
        @keydown="onEditorKeydown"
      />
      <div class="sftp-dialog__foot">
        <button class="button button--sm" type="button" @click="closeEditorDialog">关闭</button>
        <button
          class="button button--sm button--primary"
          type="button"
          :disabled="editorLoading || editorSaving || !editorDirty"
          @click="saveEditorFile"
        >
          {{ editorSaving ? '保存中…' : '保存到服务器' }}
        </button>
      </div>
    </dialog>

    <!-- chmod 权限修改 -->
    <dialog ref="chmodDialogRef" class="sftp-dialog">
      <div class="sftp-dialog__head">
        <strong>修改权限 (chmod)</strong>
        <button class="link" type="button" @click="chmodDialogRef?.close()">✕</button>
      </div>
      <p class="muted mono dialog-path">{{ chmodTarget?.path }}</p>
      <div class="chmod-grid">
        <div class="chmod-row">
          <span>所有者 (u)</span>
          <label><input type="checkbox" :checked="hasPermBit(0o400)" @change="togglePermBit(0o400)" /> 读 (4)</label>
          <label><input type="checkbox" :checked="hasPermBit(0o200)" @change="togglePermBit(0o200)" /> 写 (2)</label>
          <label><input type="checkbox" :checked="hasPermBit(0o100)" @change="togglePermBit(0o100)" /> 执行 (1)</label>
        </div>
        <div class="chmod-row">
          <span>用户组 (g)</span>
          <label><input type="checkbox" :checked="hasPermBit(0o040)" @change="togglePermBit(0o040)" /> 读 (4)</label>
          <label><input type="checkbox" :checked="hasPermBit(0o020)" @change="togglePermBit(0o020)" /> 写 (2)</label>
          <label><input type="checkbox" :checked="hasPermBit(0o010)" @change="togglePermBit(0o010)" /> 执行 (1)</label>
        </div>
        <div class="chmod-row">
          <span>其他人 (o)</span>
          <label><input type="checkbox" :checked="hasPermBit(0o004)" @change="togglePermBit(0o004)" /> 读 (4)</label>
          <label><input type="checkbox" :checked="hasPermBit(0o002)" @change="togglePermBit(0o002)" /> 写 (2)</label>
          <label><input type="checkbox" :checked="hasPermBit(0o001)" @change="togglePermBit(0o001)" /> 执行 (1)</label>
        </div>
      </div>
      <label class="chmod-input-row">
        <span>八进制模式：</span>
        <input v-model="chmodOctal" class="sftp-input mono" type="text" maxlength="4" placeholder="0644" />
      </label>
      <div class="sftp-dialog__foot">
        <button class="button button--sm" type="button" @click="chmodDialogRef?.close()">取消</button>
        <button class="button button--sm button--primary" type="button" :disabled="chmodSaving" @click="submitChmod">
          {{ chmodSaving ? '应用中…' : '应用权限' }}
        </button>
      </div>
    </dialog>
  </aside>
</template>

<style scoped>
.sftp-panel {
  display: flex;
  flex-direction: column;
  width: 24rem;
  min-width: 19rem;
  max-width: 100%;
  border-left: 1px solid rgba(255, 255, 255, 0.08);
  background: var(--color-surface);
  color: var(--color-text);
  overflow: hidden;
  transition: outline-color 0.15s ease;
}
.sftp-panel.is-dragover {
  outline: 2px dashed var(--color-accent);
  outline-offset: -3px;
}
.sftp-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0.65rem 0.85rem;
  border-bottom: 1px solid var(--color-border-soft);
  font-size: var(--text-sm);
}
.sftp-head__actions {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  font-size: 0.72rem;
}
.sftp-path,
.sftp-toolbar {
  display: flex;
  align-items: center;
  gap: 0.4rem;
  padding: 0.5rem 0.75rem;
  border-bottom: 1px solid var(--color-border-soft);
}
.sftp-input {
  flex: 1;
  min-width: 0;
  padding: 0.35rem 0.55rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-xs);
  background: var(--color-input);
  color: var(--color-text);
  font-size: var(--text-xs);
}
.sftp-status {
  margin: 0;
  padding: 0.35rem 0.75rem;
  font-size: 0.72rem;
  color: var(--color-accent);
  background: var(--color-accent-soft);
}
.sftp-error {
  margin: 0;
  padding: 0.4rem 0.75rem;
  font-size: 0.72rem;
  color: var(--color-danger);
  background: var(--color-danger-bg);
}
.sftp-list {
  flex: 1;
  margin: 0;
  padding: 0.45rem;
  list-style: none;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 0.25rem;
}
.sftp-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.4rem;
  padding: 0.35rem 0.45rem;
  border-radius: var(--radius-xs);
  border: 1px solid transparent;
}
.sftp-row:hover {
  background: rgba(255, 255, 255, 0.04);
  border-color: var(--color-border-soft);
}
.sftp-row__main {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 0.45rem;
  padding: 0;
  border: none;
  background: transparent;
  color: inherit;
  text-align: left;
  cursor: pointer;
}
.sftp-icon {
  flex-shrink: 0;
  font-size: 0.9rem;
}
.sftp-row__info {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 0.1rem;
}
.sftp-row__name {
  font-size: var(--text-xs);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.sftp-row__meta {
  font-size: 0.66rem;
  color: var(--color-text-dim);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.sftp-row__ops {
  display: flex;
  align-items: center;
  gap: 0.35rem;
  font-size: 0.7rem;
  flex-shrink: 0;
}
.sftp-empty {
  padding: 1.75rem 1rem;
  text-align: center;
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}
.sftp-dialog {
  width: min(28rem, 94vw);
  padding: 1rem 1.15rem;
  border-radius: var(--radius-md);
  border: 1px solid var(--color-border);
  background: var(--color-surface);
  color: var(--color-text);
}
.sftp-dialog::backdrop {
  background: rgba(8, 10, 16, 0.65);
  backdrop-filter: blur(4px);
}
.sftp-dialog--editor {
  width: min(56rem, 96vw);
}
.sftp-dialog__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  margin-bottom: 0.75rem;
  font-size: var(--text-sm);
}
.dialog-meta {
  margin-left: 0.65rem;
  font-size: 0.72rem;
}
.dirty-dot {
  margin-left: 0.5rem;
  color: #e8cd95;
  font-size: 0.72rem;
}
.dialog-path {
  margin: 0 0 0.75rem;
  font-size: var(--text-xs);
  word-break: break-all;
}
.sftp-editor {
  width: 100%;
  min-height: 24rem;
  max-height: 62vh;
  padding: 0.75rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-xs);
  background: #10131a;
  color: #e6ebf5;
  font-size: 0.8rem;
  line-height: 1.5;
  resize: vertical;
  tab-size: 2;
}
.chmod-grid {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
  margin-bottom: 0.85rem;
}
.chmod-row {
  display: grid;
  grid-template-columns: 5.5rem repeat(3, 1fr);
  align-items: center;
  gap: 0.4rem;
  font-size: var(--text-xs);
}
.chmod-row label {
  display: inline-flex;
  align-items: center;
  gap: 0.3rem;
}
.chmod-input-row {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  font-size: var(--text-xs);
  margin-bottom: 0.85rem;
}
.sftp-dialog__foot {
  display: flex;
  justify-content: flex-end;
  gap: 0.5rem;
  margin-top: 0.85rem;
}
.sftp-hidden-toggle {
  display: inline-flex;
  align-items: center;
  gap: 0.25rem;
  font-size: 0.7rem;
  white-space: nowrap;
  color: var(--color-text-muted);
  cursor: pointer;
}
.sftp-bookmarks {
  display: flex;
  flex-wrap: wrap;
  gap: 0.3rem;
  padding: 0.4rem 0.75rem;
  border-bottom: 1px solid var(--color-border-soft);
}
.sftp-chip {
  padding: 0.14rem 0.45rem;
  border-radius: var(--radius-xs);
  border: 1px solid var(--color-border-soft);
  background: transparent;
  color: var(--color-text-muted);
  font-size: 0.68rem;
  cursor: pointer;
}
.sftp-chip:hover,
.sftp-chip.is-active {
  border-color: var(--color-accent-border);
  background: var(--color-accent-soft);
  color: var(--color-accent);
}
.sftp-chip--star {
  margin-left: auto;
}
@media (max-width: 64rem) {
  .sftp-panel {
    width: 100%;
    min-width: 0;
    max-height: 24rem;
    border-left: none;
    border-top: 1px solid rgba(255, 255, 255, 0.08);
  }
}
</style>
