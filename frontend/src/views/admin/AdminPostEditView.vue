<script setup lang="ts">
import PostHistory from '../../components/PostHistory.vue'
import type { PostDetail } from '../../api/types'
import SaveStatus from '../../components/SaveStatus.vue'
import MarkdownTools from '../../components/MarkdownTools.vue'
const tools = ref<InstanceType<typeof MarkdownTools> | null>(null)
const previewEl = ref<HTMLElement | null>(null)
import PageHeader from '../../components/PageHeader.vue'
/**
 * 后台文章编辑器（规划书 8.4 / 8.5）。
 *
 * 草稿保护三件套：
 * 1. 每 30 秒自动保存一次（仅在内容有改动时）；
 * 2. 同时写 localStorage，防止网络中断丢失；
 * 3. 有未保存内容时关闭页面由浏览器提示。
 */
import { computed, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { onBeforeRouteLeave, useRoute, useRouter } from 'vue-router'

import {
  createCategory,
  createPost,
  createTag,
  fetchAdminPost,
  fetchCategories,
  fetchTags,
  setPostStatus,
  updatePost,
} from '../../api/blog'
import { ApiError } from '../../api/client'
import { uploadFile } from '../../api/upload'
import { POST_STATUS, type Category, type PostWritePayload, type Tag } from '../../api/types'
import AiTextAssist from '../../components/AiTextAssist.vue'
import ContentPage from '../../components/ContentPage.vue'
import DateTimeField from '../../components/DateTimeField.vue'
import FileUploader from '../../components/FileUploader.vue'
import PageState from '../../components/PageState.vue'
import SelectField from '../../components/SelectField.vue'
import ShareLink from '../../components/ShareLink.vue'
import { useDialog } from '../../composables/useDialog'
import { useLocalDraft } from '../../composables/useLocalDraft'
import { renderMarkdown } from '../../composables/useMarkdown'
import { setPageMeta } from '../../composables/usePageMeta'
import { formatDateTime } from '../../utils/format'
import { pickImageFiles } from '../../utils/clipboard'
import { areaPath, postUrl } from '../../utils/nav'
import { useToast } from '../../composables/useToast'

const AUTOSAVE_INTERVAL_MS = 30_000
const toast = useToast()
/** 与「发动态」页面约定的交接 key（规划书 9.5：超 500 字提示改为博客） */
const HANDOFF_KEY = 'qingci:handoff:post'

const route = useRoute()
const router = useRouter()

const dialog = useDialog()

/**
 * 新建文章「保存成功」后拿到的 id。
 *
 * 不能在保存后立刻 `router.replace`：`App.vue` 用 `:key="route.path"` 渲染
 * RouterView，换路径会**重建整个组件**。于是「新建 → 直接点发布」时，
 * 发布请求会落在一个已卸载的实例上——按钮的 loading 不动、状态不刷新，
 * 更糟的是新实例的 `load()` 可能把刚发布的状态读回成草稿，
 * 用户以为没成功又点一次，反而把它切回草稿。
 *
 * 所以先用本地 id 把「新建中」平滑切成「编辑中」，路由切换推迟到整个流程结束。
 */
const createdId = ref<number | null>(null)
const postId = computed(() =>
  createdId.value !== null ? String(createdId.value) : String(route.params.id ?? 'new'),
)
const isNew = computed(() => postId.value === 'new')
const storageKey = computed(() => `qingci:post-draft:${postId.value}`)

const form = reactive({
  title: '',
  slug: '',
  summary: '',
  content: '',
  cover: '',
  categoryId: null as number | null,
  tagIds: [] as number[],
})

const status = ref<number>(POST_STATUS.DRAFT)
const categories = ref<Category[]>([])
const tags = ref<Tag[]>([])

/** 分类下拉选项：首项是「未分类」（值为 null）。 */
const categoryOptions = computed(() => [
  { value: null, label: '未分类' },
  ...categories.value.map((item) => ({ value: item.id, label: item.name })),
])

const loading = ref(true)
const saving = ref(false)
const saveFailed = ref(false)
const uploadingCover = ref(false)
const uploadingImage = ref(false)
const dirty = ref(false)
const error = ref<string | null>(null)
const unauthenticated = ref(false)
const lastSavedAt = ref<string | null>(null)

let hydrating = false
let editRevision = 0
let activeSavePromise: Promise<boolean> | null = null

const contentInput = ref<HTMLTextAreaElement | null>(null)

/**
 * 预览模式：正文区在 Markdown 源码与渲染结果之间切换。
 *
 * 渲染走 `renderMarkdown`——与博客详情页**同一套管线**（markdown-it html:false +
 * DOMPurify），所见即所得才成立；代码高亮样式由该模块自带引入。
 * 预览态下纯文本粘贴不会被吃掉：`onPaste` 只在源码态的 textarea 上监听。
 */
const previewMode = ref(false)
const split = ref(false)
const focused = ref(false)
const restored = ref(false)
const narrow = matchMedia('(max-width: 75rem)')
const sheet = ref(narrow.matches)
const properties = ref<HTMLDialogElement>()
function moveProperties() {
  if (sheet.value) properties.value?.close()
  sheet.value = narrow.matches
}
function restoreVersion(post: PostDetail) {
  if (saving.value || dirty.value) return
  if (sheet.value || focused.value) properties.value?.close()
  restored.value = true
  Object.assign(form, {
    title: post.title, content: post.content, summary: post.summary ?? '',
    cover: post.cover ?? '',
    categoryId: categories.value.find(c => c.id === post.category?.id)?.id ?? null,
    tagIds: post.tags.filter(t => tags.value.some(item => item.id === t.id)).map(t => t.id),
  })
  toast.success('已载入历史版本，请核对分类、标签后手动保存')
}
const renderedPreview = computed(() => renderMarkdown(form.content))

const selectedText = ref('')
const selectionRange = ref<{ start: number; end: number } | null>(null)

/**
 * AI 写作助手处理哪段文本：**有选中就处理选中**，否则处理全文。
 * 摘要与改写对应两个不同的落点，见 `applyAI`。
 */
const aiSource = computed(() => selectedText.value || form.content)
const aiApplyLabels = computed(() => ({
  summary: '填入摘要字段',
  rewrite: selectedText.value ? '替换选中' : '替换全文',
}))

function syncSelection(): void {
  const el = contentInput.value
  if (!el) return
  if (el.selectionStart !== el.selectionEnd) {
    selectedText.value = el.value.slice(el.selectionStart, el.selectionEnd)
    selectionRange.value = { start: el.selectionStart, end: el.selectionEnd }
  } else {
    selectedText.value = ''
    selectionRange.value = null
  }
}

/**
 * 摘要填进 `summary` 字段（文章摘要本来就该是「一句话概述」），
 * 而不是往正文里塞一段；改写则替换选中或全文。
 */
function applyAI(payload: { text: string; mode: 'summary' | 'rewrite' }): void {
  if (payload.mode === 'rewrite') tools.value?.checkpoint('AI 应用前')
  if (payload.mode === 'summary') {
    form.summary = payload.text.slice(0, 500)
    toast.success('已填入摘要字段')
    return
  }
  if (selectedText.value && selectionRange.value) {
    const { start, end } = selectionRange.value
    form.content = form.content.slice(0, start) + payload.text + form.content.slice(end)
  } else {
    form.content = payload.text
  }
  selectedText.value = ''
  selectionRange.value = null
  toast.success('已应用改写')
}
/** 发布时是否同时在分享域发一条动态（规划书 9.7） */
const autoShare = ref(false)

/**
 * 预约发布时间（留空 = 立即发布）。
 *
 * 值格式 `YYYY-MM-DDTHH:mm`（**本地时间**，与 DateTimeField 的约定一致）；
 * 提交前转成带时区的 ISO，后端统一按 UTC 存。设成未来即「定时发布」——
 * 到点自动对外可见，不需要任何调度器。
 */
const scheduleAt = ref('')

let autosaveTimer: number | undefined

const heading = computed(() => (isNew.value ? '写文章' : '编辑文章'))
const isPublished = computed(() => status.value === POST_STATUS.PUBLISHED)
const savedSlug = ref('')
const publishedAt = ref<string | null>(null)
const typedSlug = computed(() => form.slug.trim())
const slugChanged = computed(() => Boolean(savedSlug.value && typedSlug.value && typedSlug.value !== savedSlug.value))
const previewUrl = computed(() => postUrl(typedSlug.value || savedSlug.value))
const slugConflict = ref('')
const slugError = computed(() => {
  const slug = typedSlug.value
  if (!slug || slug === savedSlug.value) return ''
  if (/^(search|archive)$/i.test(slug)) return '这是博客的保留路径，请换一个网址。'
  if (!/^[a-zA-Z0-9_-]+$/.test(slug)) return '只填写网址末段，可用英文字母、数字、短横线和下划线。'
  return slugConflict.value
})
watch(typedSlug, () => {
  if (error.value === slugConflict.value) error.value = null
  slugConflict.value = ''
})

function buildPayload(): PostWritePayload {
  const payload: PostWritePayload = {
    title: form.title,
    summary: form.summary || null,
    content: form.content,
    cover: form.cover || null,
    category_id: form.categoryId,
    tag_ids: [...form.tagIds],
  }
  // 新建留空时自动生成，编辑时省略未修改的地址，避免覆盖其他窗口的更新。
  if (typedSlug.value && typedSlug.value !== savedSlug.value) payload.slug = typedSlug.value
  return payload
}

function handleApiError(err: unknown, fallback: string): void {
  if (err instanceof ApiError && err.code === 20000) {
    unauthenticated.value = true
    toast.error('未登录或会话已过期，请先登录后台')
    return
  }
  const message = err instanceof Error ? err.message : fallback
  error.value = message
  toast.error(message)
}

async function load(): Promise<void> {
  loading.value = true
  hydrating = true
  error.value = null
  unauthenticated.value = false
  try {
    const [categoryList, tagList] = await Promise.all([
      fetchCategories(),
      fetchTags(),
    ])
    categories.value = categoryList
    tags.value = tagList

    if (!isNew.value) {
      const post = await fetchAdminPost(Number(postId.value))
      form.title = post.title
      form.slug = post.slug
      savedSlug.value = post.slug
      publishedAt.value = post.published_at
      form.summary = post.summary ?? ''
      form.content = post.content
      form.cover = post.cover ?? ''
      form.categoryId = post.category?.id ?? null
      form.tagIds = post.tags.map((tag) => tag.id)
      status.value = post.status
      lastSavedAt.value = post.updated_at
      dirty.value = false
      checkLocalDraft(post.updated_at)
    } else {
      // 从「发动态」跳转过来时，把内容带进来（规划书 9.5 的边界固化）
      const handoff = sessionStorage.getItem(HANDOFF_KEY)
      if (handoff) {
        sessionStorage.removeItem(HANDOFF_KEY)
        const parsed = JSON.parse(handoff) as { title?: string; content?: string }
        form.title = parsed.title ?? ''
        form.content = parsed.content ?? ''
        dirty.value = true
        editRevision += 1
        toast.success('已从「发动态」带入内容，请补充标题后保存')
      }
      // 新建页同样要检查本地草稿：否则写了一半关掉页面，30 秒一次的自动落盘
      // 虽然存在，但下一次进「新建」时没有任何恢复入口，草稿等于白存。
      checkLocalDraft(null)
    }
  } catch (err) {
    handleApiError(err, '加载失败')
  } finally {
    hydrating = false
    loading.value = false
  }
}

/**
 * 保存。`silent` 为 true 时不弹提示（自动保存用）。
 *
 * 串行化并发保存并在请求期间保护新输入；新建文章保存后只用 history.replaceState
 * 更新地址栏，避免触发 App.vue 的 `:key="route.path"` 重建组件打断输入。
 */
async function performSave(silent: boolean): Promise<boolean> {
  if (!form.title.trim()) {
    if (!silent) {
      error.value = '标题不能为空'
      toast.error('标题不能为空')
    }
    return false
  }
  saveFailed.value = false
  saving.value = true
  if (!silent) error.value = null
  const saveRev = editRevision
  const wasNew = isNew.value
  const submittedSlug = typedSlug.value
  try {
    const payload = buildPayload()
    const saved = wasNew
      ? await createPost(payload)
      : await updatePost(Number(postId.value), payload)

    status.value = saved.status
    lastSavedAt.value = saved.updated_at
    savedSlug.value = saved.slug
    publishedAt.value = saved.published_at
    slugConflict.value = ''
    // 回填后端生成的地址，避免之后仅改标题也改变链接。保存期间输入的新地址优先。
    if (typedSlug.value === submittedSlug) {
      hydrating = true
      form.slug = saved.slug
      hydrating = false
    }

    if (wasNew) {
      // 先清除旧 `new` key 的草稿，再切换 createdId，避免旧草稿残留
      clearLocalDraft()
      createdId.value = saved.id
      window.history.replaceState(window.history.state, '', areaPath('admin', `/posts/${saved.id}`))
    }

    if (editRevision === saveRev) {
      restored.value = false
      dirty.value = false
      clearLocalDraft()
    } else {
      dirty.value = true
      persistLocal()
    }

    if (silent) {
      toast.success(`已自动保存于 ${formatDateTime(saved.updated_at)}`)
    } else {
      toast.success('已保存')
    }
    return true
  } catch (err) {
    saveFailed.value = true
    if (err instanceof ApiError && err.code === 30002 && typedSlug.value === submittedSlug) {
      slugConflict.value = err.message
    }
    handleApiError(err, '保存失败')
    return false
  } finally {
    saving.value = false
  }
}

async function save(silent = false): Promise<boolean> {
  if (activeSavePromise) {
    const prev = await activeSavePromise
    if (!dirty.value) return prev
  }
  const run = performSave(silent)
  activeSavePromise = run
  try {
    return await run
  } finally {
    if (activeSavePromise === run) activeSavePromise = null
  }
}

async function togglePublish(): Promise<void> {
  if (!form.title.trim()) {
    error.value = '标题不能为空'
    toast.error('标题不能为空')
    return
  }
  if (dirty.value) {
    const savedOk = await save(true)
    if (!savedOk) return
  }
  if (isNew.value) {
    error.value = '请先保存后再发布'
    toast.error('请先保存后再发布')
    return
  }
  saveFailed.value = false
  saving.value = true
  try {
    const next = isPublished.value ? POST_STATUS.DRAFT : POST_STATUS.PUBLISHED
    // 只有「发布」时才谈预约；`new Date(...)` 按本地时区解析 DateTimeField 的值，
    // toISOString 再转成 UTC，与后端口径一致
    const scheduledAt =
      next === POST_STATUS.PUBLISHED && scheduleAt.value
        ? new Date(scheduleAt.value).toISOString()
        : null
    const updated = await setPostStatus(
      Number(postId.value),
      next,
      next === POST_STATUS.PUBLISHED && autoShare.value,
      scheduledAt,
    )
    status.value = updated.status
    publishedAt.value = updated.published_at
    toast.success(
      next === POST_STATUS.PUBLISHED
        ? updated.published_at && new Date(updated.published_at).getTime() > Date.now()
          ? '已预约发布，到点自动对外可见'
          : '已发布'
        : '已转为草稿',
    )
    if (next === POST_STATUS.PUBLISHED) scheduleAt.value = ''
  } catch (err) {
    handleApiError(err, '操作失败')
  } finally {
    saving.value = false
  }
}

// ---------------- 上传 ----------------

async function onCoverChange(files: File[]): Promise<void> {
  const file = files[0]
  if (!file || uploadingCover.value) return
  uploadingCover.value = true
  try {
    const result = await uploadFile(file, 'blog_cover')
    form.cover = result.url
    dirty.value = true
    toast.success('封面已上传')
  } catch (err) {
    handleApiError(err, '封面上传失败')
  } finally {
    uploadingCover.value = false
  }
}

async function insertImage(files: File[]): Promise<void> {
  if (!files.length || uploadingImage.value) return
  uploadingImage.value = true
  try {
    // 一次可以插多张（粘贴截图时常见），逐张上传后在**同一个位置**按顺序插入，
    // 保持用户选择的先后
    const snippets: string[] = []
    for (const file of files) {
      const result = await uploadFile(file, 'blog_image')
      snippets.push(`![${file.name}](${result.url})`)
    }
    const snippet = `\n${snippets.join('\n')}\n`
    const textarea = contentInput.value
    const cursor = textarea?.selectionStart ?? form.content.length
    form.content =
      form.content.slice(0, cursor) + snippet + form.content.slice(cursor)
    dirty.value = true
    toast.success(`已插入 ${snippets.length} 张图片`)
  } catch (err) {
    handleApiError(err, '图片上传失败')
  } finally {
    uploadingImage.value = false
  }
}

/**
 * 编辑器里直接粘贴图片（规划书 8.3：「支持图片粘贴上传」）。
 *
 * 截图后 Ctrl+V 是最常见的插图方式，要求先存盘再点「选择文件」会打断写作流。
 * 只处理**含图片**的粘贴：纯文本粘贴放行，否则会把正常贴文字也吃掉。
 */
async function onPaste(event: ClipboardEvent): Promise<void> {
  const images = pickImageFiles(event.clipboardData?.files)
  if (!images.length) return
  event.preventDefault()
  await insertImage(images)
}

// ---------------- 分类 / 标签 ----------------

async function addCategory(): Promise<void> {
  const name = await dialog.promptOne({
    title: '新建分类',
    label: '分类名称',
    placeholder: '例如：前端笔记',
    confirmText: '创建',
  })
  if (!name?.trim()) return
  try {
    const created = await createCategory({ name: name.trim() })
    // 创建接口是**幂等**的：同名会返回已有的那个。所以不能无条件 push——
    // 否则列表里会出现两条同 id 的记录（Vue 的 key 重复告警）。
    const existed = categories.value.some((item) => item.id === created.id)
    if (!existed) categories.value.push(created)
    form.categoryId = created.id
    dirty.value = true
    if (existed) toast.success(`已有同名分类「${created.name}」，已为你选中`)
  } catch (err) {
    handleApiError(err, '创建分类失败')
  }
}

async function addTag(): Promise<void> {
  const name = await dialog.promptOne({
    title: '新建标签',
    label: '标签名称',
    placeholder: '例如：Vue',
    confirmText: '创建',
  })
  if (!name?.trim()) return
  try {
    const created = await createTag({ name: name.trim() })
    const existed = tags.value.some((item) => item.id === created.id)
    if (!existed) tags.value.push(created)
    // 已勾选时也不要重复 push：后端会去重，但前端数组里留重复值不干净
    if (!form.tagIds.includes(created.id)) form.tagIds.push(created.id)
    dirty.value = true
    if (existed) toast.success(`已有同名标签「${created.name}」，已为你选中`)
  } catch (err) {
    handleApiError(err, '创建标签失败')
  }
}

// ---------------- 本地草稿与自动保存 ----------------

// 读写、清理、比时间这些都在 composable 里（含隐私模式 / 配额满 / 数据损坏的降级），
// 视图只负责「什么时候调」。
const localDraftStore = useLocalDraft<typeof form>(() => storageKey.value)

/** 模板里要显示保存时间，包一层保持原形状 */
const localDraft = computed(() => {
  const savedAt = localDraftStore.pending.value
  return savedAt ? { savedAt } : null
})

function persistLocal(): void {
  if (!dirty.value) return
  localDraftStore.save({ ...form })
}

function clearLocalDraft(): void {
  localDraftStore.clear()
}

function checkLocalDraft(serverUpdatedAt: string | null): void {
  localDraftStore.check(serverUpdatedAt)
}

function restoreLocal(): void {
  const restored = localDraftStore.take()
  if (!restored) return
  hydrating = true
  try {
    Object.assign(form, restored)
  } finally {
    hydrating = false
  }
  editRevision += 1
  dirty.value = true
  toast.success('已恢复本地草稿，记得保存')
}

/** Ctrl/⌘ + S 保存。浏览器的「另存网页」抢在这个键上，必须 preventDefault。 */
function onKeydown(event: KeyboardEvent): void {
  if (!(event.ctrlKey || event.metaKey) || event.key.toLowerCase() !== 's') return
  event.preventDefault()
  if (saving.value || activeSavePromise) return
  void save()
}

function beforeUnload(event: BeforeUnloadEvent): void {
  if (!dirty.value) return
  event.preventDefault()
  event.returnValue = ''
}

onMounted(async () => {
  narrow.addEventListener('change', moveProperties)
  setPageMeta({ title: heading.value })
  await load()
  autosaveTimer = window.setInterval(() => {
    // 改网址需要手动保存，避免输入过程中生成临时历史网址。
    if (slugChanged.value || slugError.value) return
    if (!restored.value && dirty.value && form.title.trim() && !saving.value && !activeSavePromise) {
      void save(true)
    }
  }, AUTOSAVE_INTERVAL_MS)
  window.addEventListener('beforeunload', beforeUnload)
  window.addEventListener('keydown', onKeydown)
})

onUnmounted(() => {
  narrow.removeEventListener('change', moveProperties)
  if (autosaveTimer !== undefined) window.clearInterval(autosaveTimer)
  window.removeEventListener('beforeunload', beforeUnload)
  window.removeEventListener('keydown', onKeydown)
})

onBeforeRouteLeave(async () => {
  if (!dirty.value) return true
  persistLocal()
  return dialog.confirm({
    title: '有未保存的修改',
    message: '确定离开？本地已暂存一份草稿，下次进入可以恢复。',
    confirmText: '离开',
    cancelText: '继续编辑',
  })
})

// 任何表单改动都标记为脏并写一份本地备份；同步 flush 避免 load() 赋值在下一微任务误触发
watch(
  form,
  () => {
    if (hydrating || loading.value) return
    editRevision += 1
    dirty.value = true
    persistLocal()
  },
  { flush: 'sync' },
)

watch(
  () => form.content,
  () => {
    if (hydrating) return
    selectedText.value = ''
    selectionRange.value = null
  },
)
function returnToList() {
  const list = areaPath('admin','/posts')
  if (window.history.state?.back?.split('?')[0] === list) router.back()
  else void router.push(list)
}
</script>

<template>
  <ContentPage area="admin" :class="{ writing: focused }">

    <PageHeader class="admin-sticky" :title="heading">
      <div class="head__actions">
        <SaveStatus :saving="saving" :dirty="dirty" :failed="saveFailed"
          :saved-at="lastSavedAt ? formatDateTime(lastSavedAt) : null" @retry="save(false)" />
        <button class="link" type="button" :aria-pressed="focused" @click="focused = !focused">{{ focused ? '退出专注' : '专注' }}</button>
        <button v-if="sheet || focused" class="link" type="button" @click="properties?.showModal()">属性</button>
        <button class="link" type="button" @click="split = false; previewMode = !previewMode">{{ previewMode ? '继续编辑' : '预览' }}</button>
        <button class="button button--sm" type="button" :disabled="saving" @click="save(false)">
          {{ saving ? '保存中…' : '保存' }}
        </button>
        <button class="button button--sm button--primary" type="button" :disabled="saving" @click="togglePublish">
          {{ isPublished ? '转草稿' : '发布' }}
        </button>
        <button type="button" class="link back-to-list" @click="returnToList">返回列表</button>
      </div>
    </PageHeader>

    <p v-if="unauthenticated" class="hint hint--error">
      未登录或会话已过期，请先登录后台。
    </p>
    <p v-else-if="error" class="hint hint--error">{{ error }}</p>

    <PageState v-if="loading" kind="loading" title="正在加载文章" />

    <template v-else>
      <div v-if="localDraft" class="restore">
        <span>检测到本地暂存的草稿（{{ formatDateTime(localDraft.savedAt) }}）</span>
        <button class="link" type="button" @click="restoreLocal">恢复</button>
        <button class="link link--danger" type="button" @click="clearLocalDraft">丢弃</button>
      </div>

      <p v-if="restored" class="restore">已载入历史版本，自动保存已暂停。手动保存后生效。</p>
      <form class="form" @submit.prevent="save(false)">
      <div class="manuscript">
      <label class="field">
        <span class="field__label">标题</span>
        <input v-model="form.title" class="field__input" type="text" maxlength="255" />
      </label>

      <div class="field">
        <div class="field__labelrow">
          <span class="field__label">正文（Markdown）</span>
          <div class="field__tools">
            <button type="button" class="link" :aria-pressed="split" @click="previewMode = false; split = !split">
              {{ split ? '关闭分栏' : '分栏' }}
            </button>
            <FileUploader
              v-if="!previewMode"
              accept="image/jpeg,image/png,image/webp,image/gif"
              :disabled="uploadingImage"
              :label="uploadingImage ? '上传中…' : '插入图片'"
              compact
              class="field__uploader"
              @select="insertImage"
            />
          </div>
        </div>
        <MarkdownTools ref="tools" :key="route.path" v-model="form.content" :input="contentInput"
          :preview="split ? previewEl : null" />
        <div :class="{ 'editor-split': split }">
        <textarea
          v-if="!previewMode"
          ref="contentInput"
          v-model="form.content"
          class="field__textarea" aria-label="正文（Markdown）"
          rows="22"
          spellcheck="false"
          placeholder="支持直接粘贴截图上传"
          @paste="onPaste"
          @select="syncSelection"
          @keyup="syncSelection"
          @mouseup="syncSelection"
        />
        <!-- 渲染结果已通过 markdown-it(html:false) 与 DOMPurify 双层消毒，v-html 安全 -->
        <div v-if="previewMode || split" ref="previewEl" class="markdown editor-preview" v-html="renderedPreview" />
        </div>

        <AiTextAssist
          :text="aiSource"
          :document-text="form.content"
          :summary="form.summary"
          :target="[route.path, previewMode, selectionRange?.start, selectionRange?.end].join(':')"
          empty-hint="先写点正文"
          :apply-labels="aiApplyLabels"
          @apply="applyAI"
        />
      </div>
      </div>
      <component :is="sheet || focused ? 'dialog' : 'aside'" ref="properties"
        class="properties" :class="{ 'admin-modal': sheet || focused }" aria-label="文章属性">
        <div class="property-fields">
          <div class="field__labelrow">
            <strong>文章属性</strong>
            <PostHistory v-if="!isNew" :id="Number(postId)" :dirty="dirty || saving" @restore="restoreVersion" />
            <button v-if="sheet || focused" type="button" class="link" @click="properties?.close()">完成</button>
          </div>
        <label v-if="!isPublished" class="head__auto">
          <input v-model="autoShare" type="checkbox" />
          <span>同步发动态</span>
        </label>
        <!-- 留空即立即发布；填未来时间就是预约，到点自动对外可见 -->
        <DateTimeField
          v-if="!isPublished"
          v-model="scheduleAt"
          class="head__schedule"
          placeholder="立即发布"
        />
      <div class="row">
        <div class="field">
          <div class="field__labelrow">
            <label class="field__label" for="post-slug">文章网址</label>
            <ShareLink
              v-if="isPublished && publishedAt && Date.parse(publishedAt) <= Date.now() && !slugChanged"
              :url="previewUrl" label="文章网址" variant="actions"
            />
          </div>
          <input
            id="post-slug" v-model="form.slug" class="field__input" type="text" maxlength="255"
            :placeholder="savedSlug || '留空按标题生成'" autocapitalize="none" spellcheck="false"
            aria-describedby="post-slug-hint" :aria-invalid="Boolean(slugError)"
          />
          <div id="post-slug-hint" class="slug-hint">
            <span v-if="slugError" class="slug-error" role="alert">{{ slugError }}</span>
            <template v-else>
              <span class="slug-preview" dir="ltr">{{ previewUrl }}{{ typedSlug || savedSlug ? '' : '…' }}</span>
              <span v-if="form.slug.length >= 230" class="slug-warning">已输入 {{ form.slug.length }} / 255 个字符。 </span>
              <span v-if="slugChanged" class="slug-warning">手动保存后，已发布文章的旧网址会自动跳转。</span>
              <span v-else-if="!typedSlug && savedSlug">留空保留原网址。</span>
              <span v-else-if="!typedSlug">首次保存时自动生成，之后改标题不影响网址。</span>
            </template>
          </div>
        </div>
        <!-- 不用 <label> 包住整块：里面同时有下拉与「新建」按钮，
             隐式关联会指向前者，屏幕阅读器读到的名字也不稳定。
             改成显式 for + id。 -->
        <div class="field">
          <label class="field__label" for="post-category">分类</label>
          <div class="field__inline">
            <SelectField
              id="post-category"
              v-model="form.categoryId"
              class="field__select"
              :options="categoryOptions"
              placeholder="未分类"
            />
            <button class="link" type="button" @click="addCategory">新建</button>
          </div>
        </div>
      </div>

      <label class="field">
        <span class="field__label">摘要（留空自动从正文提取）</span>
        <input v-model="form.summary" class="field__input" type="text" maxlength="500" />
      </label>

      <div class="field">
        <span class="field__label">标签</span>
        <div class="tags">
          <label v-for="item in tags" :key="item.id" class="tag">
            <input v-model="form.tagIds" type="checkbox" :value="item.id" />
            <span>{{ item.name }}</span>
          </label>
          <button class="link" type="button" @click="addTag">新建标签</button>
        </div>
      </div>

      <div class="field">
        <span class="field__label">封面</span>
        <div class="cover">
          <img v-if="form.cover" class="cover__preview" :src="form.cover" alt="封面预览" />
          <button v-if="form.cover" class="link link--danger" type="button" @click="form.cover = ''">
            移除
          </button>
        </div>
        <FileUploader
          accept="image/jpeg,image/png,image/webp"
          :disabled="uploadingCover"
          :label="uploadingCover ? '封面上传中…' : '选择封面图，或拖拽到此处'"
          hint="JPG / PNG / WebP"
          compact
          @select="onCoverChange"
        />
      </div>

        </div>
      </component>
      </form>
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

.head__auto {
  display: inline-flex;
  align-items: center;
  gap: 0.3rem;
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

/* 预约时间：只约束宽度，视觉由 DateTimeField 自己承担 */
.head__schedule {
  width: 12rem;
}

.restore {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.75rem;
  margin-bottom: 1rem;
  padding: 0.6rem 0.9rem;
  border: 1px solid var(--color-warn-soft);
  border-radius: var(--radius-sm);
  font-size: 0.8125rem;
}

.form {
  display: flex;
  flex-direction: column;
  gap: 1.1rem;
}

.row {
  display: flex;
  flex-wrap: wrap;
  gap: 1rem;
}

.row > .field {
  flex: 1;
  min-width: 14rem;
}

.field {
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
}

.field__labelrow {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
}

.editor-split { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: .6rem; }
.editor-split > * { min-height: 0; height: 60dvh; overflow: auto; resize: none; }
@media (max-width: 48rem) {
  .editor-split { grid-template-columns: minmax(0, 1fr); }
  .editor-split > * { height: 34dvh; }
}
.field__tools {
  flex-wrap: wrap;
  display: flex;
  align-items: center;
  gap: 1rem;
}

.field__label {
  font-size: 0.8125rem;
}

.slug-hint {
  color: var(--color-text-muted);
  font-size: var(--text-xs);
  line-height: 1.6;
  overflow-wrap: anywhere;
}

.slug-preview {
  display: block;
  color: var(--color-accent);
  font-family: var(--font-mono);
  user-select: all;
}

.slug-warning { color: var(--color-warn); }
.slug-error { color: var(--color-danger); }

.field__inline {
  display: flex;
  align-items: center;
  gap: 0.6rem;
}

/* SelectField 是自带边框与内边距的原子控件：**不能**套 `.field__input`——那会
   在 `.select` 外层再加一圈 padding（点击这圈空白不会触发下拉），
   若外层类还带 border 则会直接形成同心双框。这里只保证它在行内撑满。 */
.field__select {
  flex: 1;
  min-width: 0;
}

/* 输入框与文本域的视觉由全局基础组件层提供（`.field__input` / `.field__textarea`）。
   这里只覆盖一项：正文是 **Markdown 源码**编辑，等宽字体更易对齐。 */
.field__textarea {
  font-family: var(--font-mono);
}

/* 预览容器：与源码编辑区同一块「画布」（同边框 / 同底色 / 近似高度），
   切换时页面不跳；排版来自全局 `.markdown`，与博客详情页同一套。 */
.editor-preview {
  min-height: 38rem;
  padding: 0.9rem 1.1rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-input);
}

.link--active {
  color: var(--color-accent, var(--color-text));
  font-weight: 600;
}

.tags {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.75rem;
}

.tag {
  display: inline-flex;
  align-items: center;
  gap: 0.3rem;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}

.cover {
  display: flex;
  align-items: center;
  gap: 0.75rem;
}

.cover__preview {
  width: 8rem;
  border-radius: var(--radius-sm);
}

.link:hover {
  text-decoration: underline;
  text-underline-offset: 3px;
}

.form { display: grid; grid-template-columns: minmax(0, 1fr) 18rem; align-items: start; }
.manuscript, .property-fields { display: grid; grid-template-columns: minmax(0, 1fr); gap: 1rem; }
.manuscript > .field:first-child input { font-size: 1.25rem; font-weight: 600; padding: .8rem; }
aside.properties { background: var(--color-surface); border: 1px solid var(--color-border-soft); padding: 1rem; border-radius: var(--radius-lg); }
.properties .row { flex-direction: column; }
.properties .field { min-width: 0; }
.properties .head__schedule { width: 100%; }
.writing { padding-inline: 0; }
.writing .form { grid-template-columns: minmax(0, 1fr); }
.writing :deep(.shell__main) { max-width: 68rem; }
.writing .admin-sticky { top: 0; }
@media (max-width: 75rem) {
  .form { grid-template-columns: minmax(0, 1fr); }
  dialog.properties { margin: auto auto 0; width: min(100%, 40rem); border-radius: 1.25rem 1.25rem 0 0; }
}
@media (max-width: 40rem) {
  .admin-sticky :deep(.title), .back-to-list { display: none; }
  .head__actions { gap: .5rem; justify-content: space-between; width: 100%; }
  .head__actions .button { padding:.45rem .65rem; }
  .head__actions :deep(.save-badge) { width:100%; }
  .manuscript :deep(.md-tools) { padding-inline:.2rem; column-gap:.5rem; }
  .manuscript :deep(.md-tools button) { padding-inline:.1rem; }
  .manuscript > .field:first-child input { font-size:1.1rem; padding:.65rem; }
  .manuscript { gap:.6rem; }
  .head__actions :deep(.save-badge:empty) { display:none; }
}
</style>
