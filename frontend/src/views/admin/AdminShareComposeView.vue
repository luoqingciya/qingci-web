<script setup lang="ts">
import PageHeader from '../../components/PageHeader.vue'
/**
 * 后台「发动态」（规划书 9.3 / 9.4 / 9.5）。
 *
 * 边界固化：正文超过 500 字时提示「是否改为博客」，并可一键把内容带到博客编辑器
 * （通过 sessionStorage 交接，避免把长文本塞进 URL）。发布入口与「写文章」分离。
 */
import { computed, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { onBeforeRouteLeave, useRoute, useRouter } from 'vue-router'

import { createShare, fetchShare, updateShare } from '../../api/share'
import { uploadFile } from '../../api/upload'
import ContentPage from '../../components/ContentPage.vue'
import AdminNav from '../../components/AdminNav.vue'
import FileUploader from '../../components/FileUploader.vue'
import PageState from '../../components/PageState.vue'
import { useDialog } from '../../composables/useDialog'
import { useToast } from '../../composables/useToast'
import { setPageMeta } from '../../composables/usePageMeta'
import { pickImageFiles } from '../../utils/clipboard'
import { areaPath } from '../../utils/nav'

/** 超过该字数提示改用博客（规划书 9.5） */
const BLOG_HINT_THRESHOLD = 500
const MAX_IMAGES = 9
/** 交接给博客编辑器的 sessionStorage key */
const HANDOFF_KEY = 'qingci:handoff:post'

const route = useRoute()
const router = useRouter()
const toast = useToast()

const dialog = useDialog()

const shareId = computed(() => String(route.params.id ?? 'new'))
const isNew = computed(() => shareId.value === 'new')

interface ImageSlot {
  id: number
  url: string
  file?: File
  error?: string
}
let nextImageId = 0
const form = reactive({
  content: '',
  images: [] as ImageSlot[],
  mood: '',
})

const loading = ref(true)
const loadError = ref<string | null>(null)
const saving = ref(false)
const uploading = ref(false)
const incomplete = computed(() => form.images.some(image => !image.url))
let disposed = false
const error = ref<string | null>(null)
const dirty = ref(false)

let hydrating = false

const charCount = computed(() => form.content.trim().length)
const overThreshold = computed(() => charCount.value > BLOG_HINT_THRESHOLD)
const heading = computed(() => (isNew.value ? '发动态' : '编辑动态'))

function handleError(err: unknown, fallback: string): void {
  const message = err instanceof Error ? err.message : fallback
  error.value = message
  toast.error(message)
}

async function load(): Promise<void> {
  loading.value = true
  hydrating = true
  loadError.value = null
  error.value = null
  try {
    if (!isNew.value) {
      const share = await fetchShare(Number(shareId.value))
      form.content = share.content
      form.images = share.images.map(url => ({ id: ++nextImageId, url }))
      form.mood = share.mood ?? ''
      dirty.value = false
    }
  } catch (err) {
    loadError.value = err instanceof Error ? err.message : '加载失败'
  } finally {
    hydrating = false
    loading.value = false
  }
}

async function save(): Promise<void> {
  if (saving.value || uploading.value || incomplete.value || loading.value || loadError.value) return
  if (!form.content.trim() && !form.images.length) {
    error.value = '内容与图片至少填写一项'
    return
  }
  saving.value = true
  error.value = null
  try {
    const payload = {
      content: form.content.trim(),
      images: form.images.map(image => image.url),
      mood: form.mood.trim() || null,
    }
    if (isNew.value) {
      const created = await createShare(payload)
      dirty.value = false
      await router.replace(areaPath('admin', `/shares/${created.id}`))
      toast.success('已发布')
    } else {
      await updateShare(Number(shareId.value), payload)
      dirty.value = false
      toast.success('已保存')
    }
  } catch (err) {
    handleError(err, '保存失败')
  } finally {
    saving.value = false
  }
}

async function uploadImages(slots: ImageSlot[]): Promise<void> {
  if (uploading.value || saving.value || !slots.length) return
  uploading.value = true
  error.value = null
  try {
    for (const slot of slots) {
      if (disposed) break
      if (!slot.file) continue
      slot.error = undefined
      try {
        const result = await uploadFile(slot.file, 'share_image')
        slot.url = result.url
        slot.file = undefined
      } catch (err) {
        slot.error = err instanceof Error ? err.message : '图片上传失败'
      }
    }
  } finally {
    uploading.value = false
  }
}

async function onPickImages(files: File[]): Promise<void> {
  if (saving.value || !files.length) return
  if (uploading.value) {
    toast.error('请等当前图片上传完成后再添加')
    return
  }
  const start = form.images.length
  const accepted = files.slice(0, MAX_IMAGES - start)
  if (files.length > accepted.length) {
    toast.error(`一条动态最多 ${MAX_IMAGES} 张图，已忽略多出的 ${files.length - accepted.length} 张`)
  }
  // 先占位再上传，失败重试仍保留原来的顺序。重复图片也能独立移除。
  form.images.push(...accepted.map(file => ({ id: ++nextImageId, url: '', file })))
  await uploadImages(form.images.slice(start))
}

async function onPaste(event: ClipboardEvent): Promise<void> {
  const images = pickImageFiles(event.clipboardData?.files)
  if (!images.length) return
  event.preventDefault()
  await onPickImages(images)
}

/** 把当前内容交接给博客编辑器，实现规划书 9.5 的「改为博客」。 */
async function switchToBlog(): Promise<void> {
  if (form.mood.trim()) {
    const confirmed = await dialog.confirm({
      title: '改为博客文章？',
      message: '心情字段不会带入博客草稿；已上传的图片会以 Markdown 形式附在正文末尾。',
      confirmText: '继续转为博客',
      cancelText: '留在此页',
    })
    if (!confirmed) return
  }

  let content = form.content.trim()
  const firstLine = content.split('\n')[0] ?? ''
  if (form.images.length) {
    const imageBlock = form.images.map(({ url }) => `![图片](${url})`).join('\n')
    content = content ? `${content}\n\n${imageBlock}` : imageBlock
  }

  try {
    sessionStorage.setItem(
      HANDOFF_KEY,
      JSON.stringify({ title: firstLine.slice(0, 60), content }),
    )
  } catch {
    // 隐私模式下不可用，仍允许跳转后手动粘贴
  }
  // 内容已经交接给博客编辑器，这里不再算「未保存」——
  // 否则 onBeforeRouteLeave 会弹「内容将丢失」的误导性确认框。
  dirty.value = false
  void router.push(areaPath('admin', '/posts/new'))
}

function onKeydown(event: KeyboardEvent): void {
  if (event.isComposing || event.keyCode === 229) return
  if (!(event.ctrlKey || event.metaKey)) return
  const key = event.key.toLowerCase()
  if (key === 's' || event.key === 'Enter') {
    event.preventDefault()
    void save()
  }
}

function beforeUnload(event: BeforeUnloadEvent): void {
  if (!dirty.value) return
  event.preventDefault()
  event.returnValue = ''
}

onMounted(async () => {
  setPageMeta({ title: heading.value })
  await load()
  window.addEventListener('beforeunload', beforeUnload)
  window.addEventListener('keydown', onKeydown)
})

onUnmounted(() => {
  disposed = true
  window.removeEventListener('beforeunload', beforeUnload)
  window.removeEventListener('keydown', onKeydown)
})

onBeforeRouteLeave(async () => {
  if (!dirty.value) return true
  return dialog.confirm({
    title: '有未保存的修改',
    message: '确定离开？已填写的内容会丢失。',
    tone: 'warn',
    confirmText: '离开',
    cancelText: '继续编辑',
  })
})

watch(
  form,
  () => {
    if (!hydrating && !loading.value) dirty.value = true
  },
  { flush: 'sync' },
)
function returnToList() {
  const list = areaPath('admin','/shares')
  if (window.history.state?.back?.split('?')[0] === list) router.back()
  else void router.push(list)
}
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <PageHeader :title="heading">
      <div class="head__actions">
        <span v-if="!loading && !loadError && !saving && (dirty || !isNew)" role="status" :class="{ 'head__dirty': dirty }">
          {{ dirty ? '未保存' : '已保存' }}
        </span>
        <button
          class="button button--sm button--primary"
          type="button"
          :disabled="loading || Boolean(loadError) || saving || uploading || incomplete"
          @click="save"
        >
          {{ uploading ? '上传图片中…' : saving ? '保存中…' : isNew ? '发布' : '保存' }}
        </button>
        <button type="button" class="button button--sm" @click="returnToList">返回列表</button>
      </div>
    </PageHeader>

    <PageState v-if="loading" kind="loading" title="正在加载动态" />
    <PageState
      v-else-if="loadError"
      kind="error"
      title="动态加载失败"
      :description="loadError"
      action-label="重试"
      @action="load"
    />

    <template v-else>
      <p v-if="error" class="alert">{{ error }}</p>

      <div class="form" :inert="saving">
        <label class="field">
          <span class="field__label">
            正文
            <span class="counter" :class="{ 'counter--over': overThreshold }">
              {{ charCount }} 字
            </span>
          </span>
          <textarea
            v-model="form.content"
            class="textarea"
            rows="8"
            placeholder="记录点什么… 支持粘贴截图或 Ctrl/⌘ + Enter 发布"
            @paste="onPaste"
          />
        </label>

        <p v-if="overThreshold" class="boundary">
          内容已超过 {{ BLOG_HINT_THRESHOLD }} 字，这类内容更适合作为博客文章。
          <button class="link" type="button" :disabled="uploading || incomplete" @click="switchToBlog">改为博客</button>
        </p>

        <div class="field">
          <span class="field__label">图片（最多 {{ MAX_IMAGES }} 张）</span>
          <div v-if="form.images.length" class="grid">
            <div v-for="(image, index) in form.images" :key="image.id" class="grid__item">
              <img v-if="image.url" class="grid__image" :src="image.url" :alt="`第 ${index + 1} 张图片`" />
              <div v-else class="grid__pending" role="status">
                <span>{{ image.file?.name }}</span>
                <span v-if="image.error" class="hint--error">{{ image.error }}</span>
                <button v-if="image.error" class="link" type="button" :disabled="uploading"
                  @click="uploadImages([image])">重试</button>
                <span v-else>等待上传完成…</span>
              </div>
              <button
                class="grid__remove"
                type="button"
                :aria-label="`移除第 ${index + 1} 张图片`"
                :disabled="uploading"
                @click="form.images.splice(index, 1)"
              >
                ×
              </button>
            </div>
          </div>
          <p v-if="incomplete && !uploading" class="hint hint--error">请重试或移除失败的图片后再发布。</p>
          <FileUploader
            accept="image/jpeg,image/png,image/webp"
            multiple
            :disabled="uploading || form.images.length >= MAX_IMAGES"
            :label="uploading ? '上传中…' : '添加图片'"
            :hint="`最多 ${MAX_IMAGES} 张，JPG / PNG / WebP`"
            compact
            @select="onPickImages"
          />
        </div>

        <label class="field field--narrow">
          <span class="field__label">心情（可选）</span>
          <input v-model="form.mood" class="input" type="text" maxlength="32" placeholder="开心" />
        </label>
      </div>
    </template>
  </ContentPage>
</template>

<style scoped>
.head__actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
}

.head__dirty {
  font-size: 0.75rem;
  color: var(--color-warn);
}

.form {
  display: flex;
  flex-direction: column;
  gap: 1.25rem;
}

.field {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}

.field--narrow {
  max-width: 16rem;
}

.field__label {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 0.8125rem;
}

.counter {
  font-variant-numeric: tabular-nums;
}

.counter--over {
  color: var(--color-warn);
}

.textarea,
.input {
  width: 100%;
  padding: 0.6rem 0.75rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-input);
  color: var(--color-text);
  font-size: 0.9375rem;
  line-height: 1.7;
}

.textarea {
  resize: vertical;
}

.textarea:focus,
.input:focus {
  outline: none;
  border-color: var(--color-accent);
}

.boundary {
  margin: -0.5rem 0 0;
  padding: 0.6rem 0.8rem;
  border: 1px solid var(--color-warn-soft);
  border-radius: var(--radius-sm);
  font-size: 0.8125rem;
  color: var(--color-warn);
}

.grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(6rem, 1fr));
  gap: 0.5rem;
  max-width: 30rem;
}

.grid__item {
  position: relative;
}

.grid__pending {
  display: grid;
  align-content: center;
  gap: var(--space-1);
  min-height: 6rem;
  padding: 2rem var(--space-2) var(--space-2);
  font-size: var(--text-xs);
  overflow-wrap: anywhere;
  background: var(--color-surface-soft);
  border-radius: var(--radius-sm);
}

.grid__image {
  width: 100%;
  aspect-ratio: 1 / 1;
  border-radius: var(--radius-sm);
  object-fit: cover;
}

.grid__remove {
  position: absolute;
  top: 0.25rem;
  right: 0.25rem;
  width: 1.75rem;
  height: 1.75rem;
  padding: 0;
  border: none;
  border-radius: 50%;
  background: rgba(0, 0, 0, 0.65);
  color: #fff;
  font-size: 1rem;
  line-height: 1;
  cursor: pointer;
}

.link:hover {
  text-decoration: underline;
  text-underline-offset: 3px;
}

.alert {
  margin: 0 0 1rem;
  padding: 0.6rem 0.8rem;
  font-size: 0.8125rem;
}

.ok {
  margin: 0 0 1rem;
  font-size: 0.8125rem;
  color: var(--color-ok);
}
</style>
