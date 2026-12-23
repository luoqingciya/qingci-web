<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'

import { fetchPublicPaste, unlockPublicPaste, type PasteMeta } from '../../api/platform'
import SiteFooter from '../../components/SiteFooter.vue'
import SiteHeader from '../../components/SiteHeader.vue'
import { useSiteStore } from '../../stores/site'
import { useToast } from '../../composables/useToast'
import { formatDateTime } from '../../utils/format'
import { setPageMeta } from '../../composables/usePageMeta'

const route = useRoute()
const site = useSiteStore()
const toast = useToast()

const slug = String(route.params.slug ?? '')
const paste = ref<PasteMeta | null>(null)
const password = ref('')
const loading = ref(true)
const unlocking = ref(false)
const errorMsg = ref('')

async function loadMeta(): Promise<void> {
  loading.value = true
  errorMsg.value = ''
  try {
    paste.value = await fetchPublicPaste(slug)
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : '片段不存在或已销毁'
  } finally {
    loading.value = false
  }
}

async function handleUnlock(): Promise<void> {
  unlocking.value = true
  errorMsg.value = ''
  try {
    paste.value = await unlockPublicPaste(slug, password.value)
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : '解锁失败'
  } finally {
    unlocking.value = false
  }
}

async function copyContent(): Promise<void> {
  if (!paste.value?.content) return
  try {
    await navigator.clipboard.writeText(paste.value.content)
    toast.success('已复制到剪贴板')
  } catch {
    toast.error('剪贴板不可用，请手动复制')
  }
}

onMounted(() => {
  setPageMeta({ title: '加密剪贴板' })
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
        <p v-else-if="errorMsg && !paste" class="err-msg">{{ errorMsg }}</p>

        <template v-else-if="paste">
          <div class="pub-head">
            <div>
              <h1 class="pub-title">{{ paste.title || '加密文本片段' }}</h1>
              <p class="pub-meta">
                语言：{{ paste.language }} · 创建于 {{ formatDateTime(paste.created_at) }}
                <template v-if="paste.burn_after_read"> · <strong>阅后即焚</strong></template>
              </p>
            </div>
            <button v-if="paste.content !== undefined" class="button button--sm" type="button" @click="copyContent">
              复制内容
            </button>
          </div>

          <form v-if="paste.locked" class="unlock-form" @submit.prevent="handleUnlock">
            <p class="muted">
              {{ paste.burn_after_read ? '此片段已开启「阅后即焚」，查看后将立即永久销毁。' : '此片段受密码保护，请输入访问密码解锁。' }}
            </p>
            <input
              v-if="paste.has_password"
              v-model="password"
              class="input"
              type="password"
              placeholder="输入访问密码"
              required
            />
            <p v-if="errorMsg" class="err-msg">{{ errorMsg }}</p>
            <button class="button button--primary" type="submit" :disabled="unlocking">
              {{ unlocking ? '解密中…' : paste.burn_after_read ? '确认查看并销毁' : '解锁查看' }}
            </button>
          </form>

          <template v-else>
            <p v-if="paste.burned" class="burn-banner">该片段已从服务端永久销毁，请及时保存或复制。</p>
            <pre class="paste-pre"><code>{{ paste.content }}</code></pre>
          </template>
        </template>
      </div>
    </main>
    <SiteFooter :config="site.config" />
  </div>
</template>

<style scoped>
.pub-page { display: flex; flex-direction: column; min-height: 100vh; }
.pub-main { flex: 1; width: 100%; max-width: 52rem; margin: 0 auto; padding: 2.5rem 1rem 4rem; }
.pub-card { padding: 1.5rem; border: 1px solid var(--color-border); border-radius: var(--radius-xl); background: var(--color-surface); }
.pub-head { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: flex-start; gap: 1rem; margin-bottom: 1.25rem; }
.pub-title { margin: 0; font-size: 1.35rem; font-weight: 600; }
.pub-meta { margin: 0.35rem 0 0; font-size: var(--text-xs); color: var(--color-text-muted); }
.unlock-form { display: flex; flex-direction: column; gap: 0.85rem; max-width: 24rem; }
.burn-banner { margin: 0 0 0.85rem; padding: 0.6rem 0.85rem; border-radius: var(--radius-sm); background: var(--color-warn-bg); color: var(--color-warn); font-size: var(--text-xs); }
.paste-pre { margin: 0; padding: 1rem; border-radius: var(--radius-md); background: var(--color-input); border: 1px solid var(--color-border-soft); overflow-x: auto; font-size: 0.85rem; line-height: 1.55; white-space: pre-wrap; word-break: break-word; }
.err-msg { color: var(--color-danger); font-size: var(--text-sm); margin: 0; }
.muted { color: var(--color-text-muted); font-size: var(--text-sm); margin: 0; }
</style>
