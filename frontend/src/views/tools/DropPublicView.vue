<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'

import { fetchPublicFileDrop, type FileDropMeta } from '../../api/platform'
import { API_BASE, ApiError } from '../../api/client'
import SiteFooter from '../../components/SiteFooter.vue'
import SiteHeader from '../../components/SiteHeader.vue'
import { useSiteStore } from '../../stores/site'
import { formatDateTime } from '../../utils/format'
import { setPageMeta } from '../../composables/usePageMeta'

const route = useRoute()
const site = useSiteStore()

const token = String(route.params.token ?? '')
const drop = ref<FileDropMeta | null>(null)
const password = ref('')
const loading = ref(true)
const downloading = ref(false)
const exhausted = ref(false)
const errorMsg = ref('')

function fmtSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / 1024 / 1024).toFixed(2)} MB`
}

async function loadMeta(): Promise<void> {
  loading.value = true
  errorMsg.value = ''
  try {
    drop.value = await fetchPublicFileDrop(token)
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : '文件不存在或已失效'
  } finally {
    loading.value = false
  }
}

async function handleDownload(): Promise<void> {
  if (!drop.value || downloading.value || exhausted.value) return
  downloading.value = true
  errorMsg.value = ''
  try {
    const resp = await fetch(`${API_BASE}/platform/drops/s/${encodeURIComponent(token)}/download`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ password: password.value }),
    })
    if (!resp.ok) {
      let msg = '下载失败'
      try {
        const j = await resp.json()
        msg = j.message || msg
      } catch {
        // ignore
      }
      errorMsg.value = msg
      return
    }
    const blob = await resp.blob()
    const url = URL.createObjectURL(blob)
    const a = document.createElement('a')
    a.href = url
    a.download = drop.value.filename
    document.body.appendChild(a)
    a.click()
    a.remove()
    URL.revokeObjectURL(url)
    // The metadata endpoint intentionally rejects exhausted links. A successful
    // final download should not immediately be followed by that error.
    drop.value.downloads++
    exhausted.value = !!drop.value.max_downloads && drop.value.downloads >= drop.value.max_downloads
    if (!exhausted.value) {
      // Another reader may have used the remaining quota. A refresh failure
      // should never turn an already completed download into an error.
      try {
        drop.value = await fetchPublicFileDrop(token)
      } catch (err) {
        if (err instanceof ApiError && err.status === 404) exhausted.value = true
      }
    }
  } catch {
    errorMsg.value = '网络异常，请重试'
  } finally {
    downloading.value = false
  }
}

onMounted(() => {
  setPageMeta({ title: '文件中转提取' })
  void site.load()
  void loadMeta()
})
</script>

<template>
  <div class="pub-page">
    <SiteHeader area="home" />
    <main class="pub-main">
      <div class="pub-card">
        <p v-if="loading" class="muted">加载中…</p>
        <p v-else-if="errorMsg && !drop" class="err-msg">{{ errorMsg }}</p>

        <template v-else-if="drop">
          <h1 class="pub-title">{{ drop.filename }}</h1>
          <dl class="meta-grid">
            <dt>文件大小</dt><dd>{{ fmtSize(drop.size_bytes) }}</dd>
            <dt>SHA-256</dt><dd class="mono">{{ drop.sha256 }}</dd>
            <dt>下载次数</dt>
            <dd>{{ drop.downloads }}{{ drop.max_downloads ? ` / ${drop.max_downloads}` : '' }}</dd>
            <dt>过期时间</dt>
            <dd>{{ drop.expires_at ? formatDateTime(drop.expires_at) : '长期有效' }}</dd>
            <template v-if="drop.remark">
              <dt>备注</dt><dd>{{ drop.remark }}</dd>
            </template>
          </dl>

          <p v-if="exhausted" role="status">已开始下载，本次分享已结束。</p>
          <form v-else class="dl-form" @submit.prevent="handleDownload">
            <input
              v-if="drop.has_password"
              v-model="password"
              class="input"
              type="password"
              placeholder="输入提取码"
              required
            />
            <p v-if="errorMsg" class="err-msg">{{ errorMsg }}</p>
            <button class="button button--primary" type="submit" :disabled="downloading">
              {{ downloading ? '准备下载…' : '立即下载文件' }}
            </button>
          </form>
        </template>
      </div>
    </main>
    <SiteFooter :config="site.config" />
  </div>
</template>

<style scoped>
.pub-page { display: flex; flex-direction: column; min-height: 100vh; }
.pub-main { flex: 1; width: 100%; max-width: 42rem; margin: 0 auto; padding: 3rem 1rem 4rem; }
.pub-card { padding: 1.75rem; border: 1px solid var(--color-border); border-radius: var(--radius-xl); background: var(--color-surface); }
.pub-title { margin: 0 0 1.1rem; font-size: 1.35rem; word-break: break-all; }
.meta-grid { display: grid; grid-template-columns: 5.5rem minmax(0, 1fr); gap: 0.45rem 0.75rem; margin: 0 0 1.35rem; font-size: var(--text-xs); }
.meta-grid dt { color: var(--color-text-dim); }
.meta-grid dd { margin: 0; color: var(--color-text-secondary); word-break: break-all; }
.mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 0.72rem; }
.dl-form { display: flex; flex-direction: column; gap: 0.85rem; max-width: 22rem; }
.err-msg { color: var(--color-danger); font-size: var(--text-sm); margin: 0; }
.muted { color: var(--color-text-muted); font-size: var(--text-sm); margin: 0; }
</style>
