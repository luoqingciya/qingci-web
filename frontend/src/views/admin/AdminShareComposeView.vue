<script setup lang="ts">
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
import { setPageMeta } from '../../composables/usePageMeta'
import { areaPath } from '../../utils/nav'

/** 超过该字数提示改用博客（规划书 9.5） */
const BLOG_HINT_THRESHOLD = 500
const MAX_IMAGES = 9
/** 交接给博客编辑器的 sessionStorage key */
const HANDOFF_KEY = 'qingci:handoff:post'

const route = useRoute()
const router = useRouter()

const shareId = computed(() => String(route.params.id ?? 'new'))
const isNew = computed(() => shareId.value === 'new')

const form = reactive({
  content: '',
  images: [] as string[],
  mood: '',
})

const loading = ref(true)
const saving = ref(false)
const uploading = ref(false)
const error = ref<string | null>(null)
const notice = ref<string | null>(null)
const dirty = ref(false)

const charCount = computed(() => form.content.trim().length)
const overThreshold = computed(() => charCount.value > BLOG_HINT_THRESHOLD)
const heading = computed(() => (isNew.value ? '发动态' : '编辑动态'))

function handleError(err: unknown, fallback: string): void {
  error.value = err instanceof Error ? err.message : fallback
}

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    if (!isNew.value) {
      const share = await fetchShare(Number(shareId.value))
      form.content = share.content
      form.images = [...share.images]
      form.mood = share.mood ?? ''
      dirty.value = false
    }
  } catch (err) {
    handleError(err, '加载失败')
  } finally {
    loading.value = false
  }
}

async function save(): Promise<void> {
  if (!form.content.trim() && !form.images.length) {
    error.value = '内容与图片至少填写一项'
    return
  }
  saving.value = true
  error.value = null
  notice.value = null
  try {
    const payload = {
      content: form.content.trim(),
      images: [...form.images],
      mood: form.mood.trim() || null,
    }
    if (isNew.value) {
      const created = await createShare(payload)
      dirty.value = false
      await router.replace(areaPath('admin', `/shares/${created.id}`))
      notice.value = '已发布'
    } else {
      await updateShare(Number(shareId.value), payload)
      dirty.value = false
      notice.value = '已保存'
    }
  } catch (err) {
    handleError(err, '保存失败')
  } finally {
    saving.value = false
  }
}

async function onPickImages(event: Event): Promise<void> {
  const input = event.target as HTMLInputElement
  const files = Array.from(input.files ?? [])
  input.value = ''
  if (!files.length) return

  uploading.value = true
  error.value = null
  try {
    for (const file of files) {
      if (form.images.length >= MAX_IMAGES) break
      const result = await uploadFile(file, 'share_image')
      form.images.push(result.url)
      dirty.value = true
    }
  } catch (err) {
    handleError(err, '图片上传失败')
  } finally {
    uploading.value = false
  }
}

function removeImage(url: string): void {
  form.images = form.images.filter((item) => item !== url)
  dirty.value = true
}

/** 把当前内容交接给博客编辑器，实现规划书 9.5 的「改为博客」。 */
function switchToBlog(): void {
  const content = form.content.trim()
  const firstLine = content.split('\n')[0] ?? ''
  try {
    sessionStorage.setItem(
      HANDOFF_KEY,
      JSON.stringify({ title: firstLine.slice(0, 60), content }),
    )
  } catch {
    // 隐私模式下不可用，仍允许跳转后手动粘贴
  }
  void router.push(areaPath('admin', '/posts/new'))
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
})

onUnmounted(() => window.removeEventListener('beforeunload', beforeUnload))

onBeforeRouteLeave(() => {
  if (!dirty.value) return true
  return window.confirm('有未保存的修改，确定离开？')
})

watch(form, () => {
  if (!loading.value) dirty.value = true
})
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <div class="head">
      <h1 class="title">{{ heading }}</h1>
      <div class="head__actions">
        <span v-if="dirty" class="head__dirty">未保存</span>
        <button class="button button--primary" type="button" :disabled="saving" @click="save">
          {{ saving ? '保存中…' : isNew ? '发布' : '保存' }}
        </button>
        <RouterLink class="button" :to="areaPath('admin', '/shares')">返回列表</RouterLink>
      </div>
    </div>

    <p v-if="error" class="alert">{{ error }}</p>
    <p v-else-if="notice" class="ok">{{ notice }}</p>

    <div class="form">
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
          placeholder="记录点什么…"
        />
      </label>

      <p v-if="overThreshold" class="boundary">
        内容已超过 {{ BLOG_HINT_THRESHOLD }} 字，这类内容更适合作为博客文章。
        <button class="link" type="button" @click="switchToBlog">改为博客</button>
      </p>

      <div class="field">
        <span class="field__label">图片（最多 {{ MAX_IMAGES }} 张）</span>
        <div v-if="form.images.length" class="grid">
          <div v-for="image in form.images" :key="image" class="grid__item">
            <img class="grid__image" :src="image" alt="" />
            <button class="grid__remove" type="button" @click="removeImage(image)">
              ×
            </button>
          </div>
        </div>
        <label class="upload">
          <input
            class="hidden"
            type="file"
            accept="image/jpeg,image/png,image/webp"
            multiple
            :disabled="uploading || form.images.length >= MAX_IMAGES"
            @change="onPickImages"
          />
          <span class="link">{{ uploading ? '上传中…' : '添加图片' }}</span>
        </label>
      </div>

      <label class="field field--narrow">
        <span class="field__label">心情（可选）</span>
        <input v-model="form.mood" class="input" type="text" maxlength="32" placeholder="开心" />
      </label>
    </div>
  </ContentPage>
</template>

<style scoped>
.head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 1rem;
  margin-bottom: 1.25rem;
}

.title {
  margin: 0;
  font-size: 1.5rem;
  font-weight: 600;
}

.head__actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
}

.head__dirty {
  font-size: 0.75rem;
  color: #e0af68;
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
  color: var(--color-text-muted);
}

.counter {
  font-variant-numeric: tabular-nums;
}

.counter--over {
  color: #e0af68;
}

.textarea,
.input {
  width: 100%;
  padding: 0.6rem 0.75rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: rgba(255, 255, 255, 0.03);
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
  border: 1px solid rgba(224, 175, 104, 0.45);
  border-radius: 0.375rem;
  font-size: 0.8125rem;
  color: #e0af68;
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

.grid__image {
  width: 100%;
  aspect-ratio: 1 / 1;
  border-radius: 0.375rem;
  object-fit: cover;
}

.grid__remove {
  position: absolute;
  top: 0.2rem;
  right: 0.2rem;
  width: 1.25rem;
  height: 1.25rem;
  padding: 0;
  border: none;
  border-radius: 50%;
  background: rgba(0, 0, 0, 0.6);
  color: #fff;
  font-size: 0.875rem;
  line-height: 1;
  cursor: pointer;
}

.upload {
  align-self: flex-start;
}

.hidden {
  display: none;
}

.button {
  padding: 0.45rem 1rem;
  border: 1px solid var(--color-border);
  border-radius: 0.375rem;
  background: transparent;
  font-size: 0.8125rem;
  cursor: pointer;
}

.button:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

.button--primary {
  border-color: var(--color-accent);
  color: var(--color-accent);
}

.link {
  padding: 0;
  border: none;
  background: none;
  font-size: 0.8125rem;
  color: var(--color-accent);
  cursor: pointer;
}

.link:hover {
  text-decoration: underline;
  text-underline-offset: 3px;
}

.alert {
  margin: 0 0 1rem;
  padding: 0.6rem 0.8rem;
  border: 1px solid rgba(247, 118, 142, 0.5);
  border-radius: 0.375rem;
  font-size: 0.8125rem;
  color: #f7768e;
}

.ok {
  margin: 0 0 1rem;
  font-size: 0.8125rem;
  color: #9ece6a;
}
</style>
