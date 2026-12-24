<script setup lang="ts">
import { useAuthStore } from '../../stores/auth'
import AdminHorizon from '../../components/AdminHorizon.vue'
import { Eye, Images, Smile, Send, Save, ArrowLeft, ArrowRight, X } from '@lucide/vue'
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
const auth = useAuthStore()
const author = computed(() => auth.user?.display_name || auth.user?.username || '站长')
const moods = ['开心', '平静', '期待', '感慨', '疲惫']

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
const previewImages = computed(() => form.images.filter(image => image.url))
const dragging = ref<number>()
const dropTarget = ref<number>()
const sortMessage = ref('')

function endDrag() {
  dragging.value = dropTarget.value = undefined
}
function startDrag(event: DragEvent, index: number) {
  if (uploading.value || !event.dataTransfer) return
  dragging.value = index
  event.dataTransfer.setData('application/x-qingci-share-image', String(index))
  event.dataTransfer.effectAllowed = 'move'
}
function moveImage(from: number | undefined, to: number) {
  endDrag()
  if (from == null || from === to || uploading.value || saving.value || !form.images[to]) return
  const moved = form.images[from]
  if (!moved) return
  form.images.splice(from, 1)
  form.images.splice(to, 0, moved)
  sortMessage.value = `第 ${from + 1} 张图片已移至第 ${to + 1} 位`
}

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
  endDrag()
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

    <PageHeader class="admin-sticky" :title="heading">
      <div class="head__actions">
        <button
          class="button button--sm button--primary"
          type="button"
          :disabled="loading || Boolean(loadError) || saving || uploading || incomplete || (!charCount && !form.images.length)"
          @click="save"
        >
          <component :is="isNew ? Send : Save" :size="15" aria-hidden="true" />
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
        <section class="composer" aria-label="动态编辑器">
          <div class="byline">
            <span class="avatar" aria-hidden="true">{{ Array.from(author)[0] }}</span>
            <div>
              <strong>{{ author }}</strong>
              <span role="status" :class="{ 'head__dirty':dirty }">
                {{ saving ? '保存中…' : dirty ? '草稿 · 未保存' : isNew ? '新草稿' : '已保存' }}
              </span>
            </div>
            <span class="counter" :class="{ 'counter--over': overThreshold }">
              {{ charCount }} 字
            </span>
          </div>
          <textarea
            aria-label="动态正文"
            v-model="form.content"
            class="textarea"
            rows="6"
            placeholder="此刻想分享什么？"
            @paste="onPaste"
          />
          <div class="editor-help">支持粘贴图片<span>Ctrl / ⌘ + Enter {{ isNew ? '发布' : '保存' }}</span></div>

          <p v-if="overThreshold" class="boundary">
            内容已超过 {{ BLOG_HINT_THRESHOLD }} 字，这类内容更适合作为博客文章。
            <button class="link" type="button" :disabled="uploading || incomplete" @click="switchToBlog">改为博客</button>
          </p>

          <div class="field media">
            <span class="field__label"><Images :size="17" aria-hidden="true" /> 图片 <span class="counter">{{ form.images.length }} / {{ MAX_IMAGES }}</span></span>
            <span role="status" class="sr-only">{{ sortMessage }}</span>
            <div v-if="form.images.length" class="grid">
              <div v-for="(image, index) in form.images" :key="image.id" class="grid__item"
                :class="{ 'is-target':dropTarget === index && dragging !== index }"
                :draggable="!uploading && form.images.length > 1"
                @dragstart="startDrag($event, index)" @dragend="endDrag"
                @dragover.prevent="dragging != null && (dropTarget = index)"
                @drop.prevent="moveImage(dragging, index)">
                <div v-if="form.images.length > 1" class="reorder">
                  <button type="button" :disabled="uploading || !index" :aria-label="`前移第 ${index+1} 张图片`" @click="moveImage(index,index-1)">
                    <ArrowLeft :size="16" aria-hidden="true" />
                  </button>
                  <button type="button" :disabled="uploading || index === form.images.length - 1" :aria-label="`后移第 ${index+1} 张图片`" @click="moveImage(index,index+1)">
                    <ArrowRight :size="16" aria-hidden="true" />
                  </button>
                </div>
                <img v-if="image.url" draggable="false" class="grid__image" :src="image.url" :alt="`第 ${index + 1} 张图片`" />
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
                  <X :size="16" aria-hidden="true" />
                </button>
              </div>
            </div>
            <p v-if="incomplete && !uploading" class="hint hint--error">请重试或移除失败的图片后再发布。</p>
            <FileUploader
              :key="form.images.length"
              accept="image/jpeg,image/png,image/webp"
              multiple
              :disabled="uploading || form.images.length >= MAX_IMAGES"
              :label="uploading ? '上传中…' : '添加图片'"
              hint="可拖入或粘贴 · JPG / PNG / WebP"
              @select="onPickImages"
            />
          </div>

          <div class="field">
            <label for="share-mood" class="field__label"><Smile :size="17" aria-hidden="true" /> 心情（可选）</label>
            <div class="moods">
              <button v-for="mood in moods" :key="mood" type="button" :aria-pressed="form.mood === mood"
                @click="form.mood = form.mood === mood ? '' : mood">{{ mood }}</button>
              <input id="share-mood" v-model="form.mood" class="input" type="text" maxlength="32" placeholder="自定义心情" />
            </div>
          </div>
        </section>
        <aside class="post-preview" aria-label="动态预览">
          <div class="preview-head"><Eye :size="17" aria-hidden="true" /> 实时预览</div>
          <div v-if="!charCount && !previewImages.length && !form.mood.trim()" class="post-empty">
            <AdminHorizon />
            <p>写下此刻，预览动态的排版。</p>
          </div>
          <article v-else>
            <div class="post-meta">动态 <span v-if="form.mood.trim()">{{ form.mood.trim() }}</span></div>
            <p v-if="charCount" class="post-body">{{ form.content.trim() }}</p>
            <div v-if="previewImages.length" class="post-grid" :data-count="previewImages.length">
              <img v-for="(image,index) in previewImages" :key="image.id" :src="image.url" :alt="`预览图片 ${index + 1}`" />
            </div>
          </article>
        </aside>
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


.form {
  display:grid; grid-template-columns:minmax(0,1.65fr) minmax(0,1fr);
  background:var(--color-surface); border:1px solid var(--color-border-soft);
  border-radius:var(--radius-lg); overflow:clip;
}
.composer,.post-preview { padding:clamp(1rem,2vw,1.7rem); min-width:0; }
.byline,.editor-help,.preview-head,.post-meta,.moods { display:flex; align-items:center; gap:.6rem; flex-wrap:wrap; }
.byline { font-size:var(--text-sm); margin-bottom:1.1rem; }
.byline strong { display:block; overflow-wrap:anywhere; }
.byline > div { min-width:0; }
.byline [role=status] { color:var(--color-text-muted); font-size:var(--text-xs); }
.byline .head__dirty { color:var(--color-warn); }
.avatar {
  display:grid; place-items:center; background:linear-gradient(145deg,var(--color-accent),var(--color-accent-2));
  border-radius:50%; font-size:1.1rem; font-weight:600; color:var(--color-bg-deep); width:2.65rem; height:2.65rem;
}
.editor-help { font-size:var(--text-xs); color:var(--color-text-muted); justify-content:space-between; padding:.5rem 0; }
.field { min-width:0; display:flex; flex-direction:column; gap:.7rem; margin-top:1.15rem; }
.media .uploader { justify-content:center; }
.field__label { display:flex; align-items:center; gap:.5rem; font-size:var(--text-sm); font-weight:600; }
.field__label svg { color:var(--color-accent); }
.moods button {
  min-height:var(--tap-size); padding:.25rem .75rem; color:var(--color-text-secondary); cursor:pointer;
  background:var(--color-hover); border:1px solid transparent; border-radius:var(--radius-pill); font-size:var(--text-xs);
}
.moods button:is(:hover,[aria-pressed=true]) { background:var(--color-accent-soft); color:var(--color-accent); border-color:var(--color-accent-border); }
.moods .input { flex:1 1 8rem; min-width:0; }
.post-preview { border-left:1px solid var(--color-border-soft); background:radial-gradient(ellipse at 50% 28%,#292834,#151a28 55%,#10131d); }
.preview-head,.post-meta,.post-empty { font-size:var(--text-sm); color:var(--color-text-muted); }
.post-meta { overflow-wrap:anywhere; font-size:var(--text-xs); }
.post-meta span { color:var(--color-accent); background:var(--color-accent-soft); padding:.18rem .55rem; border-radius:var(--radius-sm); }
.post-preview article { margin-top:1.25rem; border-left:1px solid var(--color-accent-border); padding-left:1.1rem; }
.post-body { white-space:pre-wrap; overflow-wrap:anywhere; line-height:1.9; font-size:.9375rem; margin:.8rem 0 0; }
.post-grid { display:grid; grid-template-columns:repeat(3,minmax(0,1fr)); gap:.4rem; margin-top:.85rem; }
.post-grid img { width:100%; aspect-ratio:1; border-radius:var(--radius-sm); object-fit:cover; }
.post-grid[data-count="1"] { grid-template-columns:1fr; }
.post-grid[data-count="1"] img { aspect-ratio:auto; }
.post-grid:is([data-count="2"],[data-count="4"]) { grid-template-columns:repeat(2,minmax(0,1fr)); }
.post-empty { overflow:hidden; text-align:center; padding:5rem 0; }
.post-empty .horizon { width:150%; margin-left:-48%; mask-image:radial-gradient(ellipse 54% 61% at 60% 53%,#000 54%,transparent); }
.counter { margin-left:auto; color:var(--color-text-muted); font-size:var(--text-xs); font-variant-numeric:tabular-nums; font-weight:400; }
@media(max-width:65rem) {
  .form { grid-template-columns:minmax(0,1fr); }
  .post-preview { border-left:0; border-top:1px solid var(--color-border-soft); }
  .post-empty { padding:1rem 0; }
  .post-empty .horizon { max-height:8rem; }
}
@media(max-width:40rem) {
  .editor-help span { display:none; }
  .moods { gap:.4rem; }
  .moods button { padding-inline:.6rem; }
  .grid__item .grid__remove { width:44px; height:44px; }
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
  display:block; min-height:11rem;
  resize: vertical;
}

.textarea:focus,
.input:focus {
  outline: none;
  border-color: var(--color-accent);
}

.boundary {
  margin: .35rem 0 0;
  padding: 0.6rem 0.8rem;
  border: 1px solid var(--color-warn-soft);
  border-radius: var(--radius-sm);
  font-size: 0.8125rem;
  color: var(--color-warn);
}

.grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(100%,7rem), 1fr));
  gap: 0.5rem;
  max-width: 30rem;
}

.grid__item {
  position:relative; min-width:0; display:flex; flex-direction:column; border-radius:var(--radius-sm);
}
.grid__item[draggable=true] { cursor:grab; }
.grid__item.is-target { outline:2px solid var(--color-accent); outline-offset:2px; }
.reorder { order:1; display:flex; justify-content:space-between; }
.reorder button,.grid__remove { display:grid; place-items:center; cursor:pointer; border:0; color:var(--color-text); }
.reorder button { min-height:var(--tap-size); flex:1; background:transparent; }
.reorder button:disabled { cursor:default; opacity:.4; }
.reorder button:enabled:hover { color:var(--color-accent); background:var(--color-hover); }
.sr-only { position:absolute; clip-path:inset(50%); width:1px; height:1px; overflow:hidden; }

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
  width: 2rem;
  height: 2rem;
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
