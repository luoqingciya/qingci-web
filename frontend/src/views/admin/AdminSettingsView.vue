<script setup lang="ts">
import { useSaveShortcut } from '../../composables/useSaveShortcut'

import PageHeader from '../../components/PageHeader.vue'
/**
 * 站点设置（规划书 7.x / 视觉改版的「外观」部分）。
 *
 * 分三段：站点信息 / 外观 / 备案。外观一段会**即时预览**——
 * 改背景图、模糊、遮罩、主色时立刻把 CSS 变量写到根元素，
 * 不必保存就能看到效果，不满意直接改回来。
 *
 * 保存时只提交**改动过的字段**（`dirty` 集合），避免把整份配置覆盖回去：
 * 站点配置是多处共用的，全量覆盖容易把别处刚改的东西冲掉。
 */
import { computed, onMounted, onUnmounted, reactive, ref } from 'vue'
import { onBeforeRouteLeave } from 'vue-router'

import { fetchSiteConfig, updateSiteConfig } from '../../api/home'
import { uploadFile } from '../../api/upload'
import {
  fetchMaintenanceStatus,
  runMaintenanceNow,
  type MaintenanceStatus,
} from '../../api/workspace'
import type { SiteConfig, SiteTheme } from '../../api/types'
import AdminNav from '../../components/AdminNav.vue'
import ContentPage from '../../components/ContentPage.vue'
import FileUploader from '../../components/FileUploader.vue'
import PageState from '../../components/PageState.vue'
import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
import { useSiteStore } from '../../stores/site'
import {
  DEFAULT_ACCENT,
  DEFAULT_ACCENT_SECONDARY,
  applyThemeVars,
  buildThemePatch,
  buildThemeVars,
} from '../../utils/theme'
import { useToast } from '../../composables/useToast'

const site = useSiteStore()
const toast = useToast()
const dialog = useDialog()

const loading = ref(true)
const loadError = ref<string | null>(null)
const saving = ref(false)
const saveButton = ref<HTMLButtonElement | null>(null)
useSaveShortcut(saveButton)
const saveFailed = ref(false)
const uploading = ref(false)
const maintenance = ref<MaintenanceStatus | null>(null)
const runningMaintenance = ref(false)

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`
}

async function loadMaintenance(): Promise<void> {
  try {
    maintenance.value = await fetchMaintenanceStatus()
  } catch {
    // 维护卡片为辅助信息，不阻塞主设置页加载
  }
}

async function triggerMaintenance(): Promise<void> {
  runningMaintenance.value = true
  try {
    const res = await runMaintenanceNow()
    if (res.skipped) {
      toast.success(res.reason || '已有规整任务正在运行')
    } else {
      const cleaned =
        (res.expired_sessions ?? 0) +
        (res.expired_pending_tokens ?? 0) +
        (res.expired_passkey_challenges ?? 0) +
        (res.purged_snapshots ?? 0) +
        (res.purged_orphan_files ?? 0)
      toast.success(
        `数据库规整完成：清理 ${cleaned} 项过期/孤儿数据，刷新 ${res.analyzed_tables ?? 0} 张表索引统计`,
      )
    }
    await loadMaintenance()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '数据库规整失败')
  } finally {
    runningMaintenance.value = false
  }
}

const form = reactive({
  site_name: '',
  tagline: '',
  favicon: '',
  footer_text: '',
  about_content: '',
})

const theme = reactive<SiteTheme>({
  background_image: null,
  background_blur: 6,
  background_dim: 58,
  background_fixed: true,
  accent: null,
  accent_secondary: null,
})

const icp = reactive({ enabled: false, number: '', link: '' })
const police = reactive({ enabled: false, number: '', link: '', icon: '' })

// ---------------- 首页轮播与页脚社交链接 ----------------
//
// 这两块前台早就实现了（首页全屏轮播、页脚社交图标），但后台一直没有入口，
// 只能改库或改代码。顺序即展示顺序，因此提供上移/下移。

const heroImages = ref<string[]>([])
const socialLinks = ref<{ name: string; url: string }[]>([])
const heroUploading = ref(false)

const iconUploading = ref(false)
const iconError = ref(false)
const faviconUploading = ref(false)

/** 记录被改动过的字段，保存时只提交这些 */
const dirty = ref(new Set<string>())
function mark(field: string): void {
  const next = new Set(dirty.value)
  next.add(field)
  dirty.value = next
}

const PRESET_ACCENTS: { label: string; accent: string; secondary: string }[] = [
  { label: '原神金 · 浅金', accent: DEFAULT_ACCENT, secondary: DEFAULT_ACCENT_SECONDARY },
  { label: '暖橙 · 金', accent: '#ffb178', secondary: '#d3bc8e' },
  { label: '樱粉 · 天青', accent: '#ff9ec7', secondary: '#7fd7ff' },
  { label: '薄荷 · 天青', accent: '#7ee7c7', secondary: '#7fd7ff' },
]

/**
 * 预览必须与 `utils/theme.ts` 的 `buildThemeVars` 走**同一个公式**——
 * 否则「预览和保存后不一样」。直接把变量推给 CSS，预览用的就是真实值。
 */
const accentPreview = computed(
  () =>
    buildThemeVars({
      ...theme,
      accent: theme.accent || DEFAULT_ACCENT,
      accent_secondary: theme.accent_secondary || DEFAULT_ACCENT_SECONDARY,
    })['--gradient-accent'],
)

function applyPreview(): void {
  applyThemeVars(buildThemeVars({ ...theme }))
}

function pickPreset(item: { accent: string; secondary: string }): void {
  theme.accent = item.accent
  theme.accent_secondary = item.secondary
  mark('theme')
  applyPreview()
}

function clearBackground(): void {
  theme.background_image = null
  mark('theme')
  applyPreview()
}

/** 颜色选择器回退：null 时显示默认色，选中后写入表单。 */
function onAccentPicked(event: Event, key: 'accent' | 'accent_secondary'): void {
  const value = (event.target as HTMLInputElement).value
  theme[key] = value
  onThemeChange()
}

function onThemeChange(): void {
  mark('theme')
  applyPreview()
}

async function onUpload(files: File[]): Promise<void> {
  const file = files[0]
  if (!file) return
  uploading.value = true
  try {
    const result = await uploadFile(file, 'site_background')
    theme.background_image = result.url
    mark('theme')
    applyPreview()
    toast.success('背景图已上传，记得保存')
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '上传失败')
  } finally {
    uploading.value = false
  }
}

async function onPoliceIconUpload(files: File[]): Promise<void> {
  const file = files[0]
  if (!file) return
  iconUploading.value = true
  try {
    // `beian_icon` 场景属 RAW：**不转 WebP**，保留 PNG/SVG 原样
    // （公安备案图标有官方样式，重编码可能失真）。
    const result = await uploadFile(file, 'beian_icon')
    police.icon = result.url
    iconError.value = false
    mark('police')
    toast.success('图标已上传，记得保存')
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '图标上传失败')
  } finally {
    iconUploading.value = false
  }
}

async function onFaviconUpload(files: File[]): Promise<void> {
  const file = files[0]
  if (!file) return
  faviconUploading.value = true
  try {
    // `site_icon` 属 RAW：png / svg / ico 原样保存，不转 WebP
    // ——部分浏览器不认 WebP 格式的 favicon
    const result = await uploadFile(file, 'site_icon')
    form.favicon = result.url
    mark('favicon')
    toast.success('图标已上传，记得保存')
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '图标上传失败')
  } finally {
    faviconUploading.value = false
  }
}

function clearFavicon(): void {
  form.favicon = ''
  mark('favicon')
}

async function onHeroUpload(files: File[]): Promise<void> {
  const file = files[0]
  if (!file) return
  heroUploading.value = true
  try {
    const result = await uploadFile(file, 'site_background')
    heroImages.value = [...heroImages.value, result.url].slice(0, 10)
    mark('hero_images')
    toast.success('轮播图已上传，记得保存')
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '上传失败')
  } finally {
    heroUploading.value = false
  }
}

function removeHeroImage(index: number): void {
  heroImages.value = heroImages.value.filter((_, position) => position !== index)
  mark('hero_images')
}

/** 顺序即首页轮播顺序，上移/下移比「删了重加」自然得多。 */
function moveHeroImage(index: number, delta: number): void {
  const target = index + delta
  if (target < 0 || target >= heroImages.value.length) return
  const next = [...heroImages.value]
  ;[next[index], next[target]] = [next[target], next[index]]
  heroImages.value = next
  mark('hero_images')
}

function addSocialLink(): void {
  if (socialLinks.value.length >= 10) return
  socialLinks.value = [...socialLinks.value, { name: '', url: '' }]
}

function removeSocialLink(index: number): void {
  socialLinks.value = socialLinks.value.filter((_, position) => position !== index)
  mark('social_links')
}

/** 任何输入都算改动；保存时才过滤掉空行。 */
function onSocialChange(): void {
  mark('social_links')
}

async function save(): Promise<void> {
  const fields = dirty.value
  if (!fields.size) {
    toast.success('没有需要保存的改动')
    return
  }

  const payload: Record<string, unknown> = {}
  if (fields.has('site_name')) payload.site_name = form.site_name.trim()
  if (fields.has('tagline')) payload.tagline = form.tagline.trim() || null
  if (fields.has('favicon')) payload.favicon = form.favicon.trim() || null
  if (fields.has('footer_text')) payload.footer_text = form.footer_text.trim() || null
  if (fields.has('about_content')) payload.about_content = form.about_content
  if (fields.has('hero_images')) {
    payload.hero_images = heroImages.value.map((url) => url.trim()).filter(Boolean)
  }
  if (fields.has('social_links')) {
    const trimmed = socialLinks.value.map((link) => ({
      name: link.name.trim(),
      url: link.url.trim(),
    }))
    const hasIncomplete = trimmed.some((link) => Boolean(link.name) !== Boolean(link.url))
    if (hasIncomplete) {
      toast.error('有未填完整的社交链接，请补全名称和地址或移除该行后再保存')
      return
    }
    payload.social_links = trimmed.filter((link) => link.name && link.url)
  }
  if (fields.has('icp')) {
    payload.icp_enabled = icp.enabled
    payload.icp_number = icp.number.trim() || null
    payload.icp_link = icp.link.trim() || null
  }
  if (fields.has('police')) {
    payload.police_enabled = police.enabled
    payload.police_number = police.number.trim() || null
    payload.police_link = police.link.trim() || null
    payload.police_icon = police.icon.trim() || null
  }
  if (fields.has('theme')) {
    // theme 必须**嵌套**提交（payload.theme = {...}）。组装与校验抽在
    // buildThemePatch 里（纯函数，有单测）：平铺到顶层会被后端当未知字段忽略，
    // 导致请求体变空、报 10001「没有需要更新的字段」。
    const result = buildThemePatch(theme)
    if (result.error) {
      toast.error(result.error)
      return
    }
    payload.theme = result.patch
  }

  saveFailed.value = false
  saving.value = true
  try {
    const next: SiteConfig = await updateSiteConfig(payload)
    site.setConfig(next)
    if (dirty.value === fields) fill(next)
    toast.success('已保存')
  } catch (err) {
    saveFailed.value = true
    toast.error(err instanceof Error ? err.message : '保存失败')
  } finally {
    saving.value = false
  }
}

function fill(config: SiteConfig): void {
  form.site_name = config.site_name
  form.tagline = config.tagline ?? ''
  form.favicon = config.favicon ?? ''
  form.footer_text = config.footer_text ?? ''
  heroImages.value = [...(config.hero_images ?? [])]
  socialLinks.value = (config.social_links ?? []).map((link) => ({
    name: link.name,
    url: link.url,
  }))
  Object.assign(theme, config.theme)
  icp.enabled = config.icp_enabled
  icp.number = config.icp_number ?? ''
  icp.link = config.icp_link ?? ''
  police.enabled = config.police_enabled
  police.number = config.police_number ?? ''
  police.link = config.police_link ?? ''
  police.icon = config.police_icon ?? ''
  dirty.value = new Set()
  // 撤销预览：把页面上的 CSS 变量同步回「已保存」的外观
  // （「放弃改动」走的就是 load → fill 这条路）
  applyPreview()
}

async function load(silent = false): Promise<void> {
  if (!silent) loading.value = true
  loadError.value = null
  try {
    // 关于内容不在公开配置里，需要单独取
    const [config, about] = await Promise.all([
      fetchSiteConfig(),
      import('../../api/home').then((mod) => mod.fetchAbout()),
    ])
    fill(config)
    form.about_content = about.about_content
  } catch (err) {
    const msg = err instanceof Error ? err.message : '加载失败'
    if (silent) {
      toast.error(msg)
    } else {
      loadError.value = msg
    }
  } finally {
    loading.value = false
  }
}

async function discardChanges(): Promise<void> {
  if (!dirty.value.size || saving.value) return
  const confirmed = await dialog.confirm({
    title: '放弃未保存的改动？',
    message: `确定放弃这 ${dirty.value.size} 项未保存的修改并恢复为已保存的配置吗？`,
    tone: 'danger',
    confirmText: '放弃改动',
    cancelText: '继续编辑',
  })
  if (!confirmed) return
  await load(true)
  toast.success('已恢复为已保存的配置')
}

function beforeUnload(event: BeforeUnloadEvent): void {
  if (!dirty.value.size || saving.value) return
  event.preventDefault()
  event.returnValue = ''
}

onMounted(() => {
  setPageMeta({ title: '站点设置' })
  window.addEventListener('beforeunload', beforeUnload)
  void load()
  void loadMaintenance()
})

/**
 * 未保存就离开时先确认。
 *
 * 这一页很长（站点信息 + 外观 + 首页轮播 + 备案），保存按钮原本只在最顶部，
 * 用户改完底部内容点左侧导航切走，改动就静默消失了。
 */
onBeforeRouteLeave(async () => {
  if (!dirty.value.size || saving.value) return true
  return dialog.confirm({
    title: '放弃未保存的改动？',
    message: `还有 ${dirty.value.size} 项改动没有保存，离开后将丢失。`,
    confirmText: '放弃并离开',
    cancelText: '留在此页',
    tone: 'danger',
  })
})

onUnmounted(() => {
  window.removeEventListener('beforeunload', beforeUnload)
  // 离开页面时把预览撤掉，回到已保存的外观
  applyThemeVars(buildThemeVars(site.config?.theme))
})
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <PageHeader title="站点设置">
      <div class="head__actions">
        <span v-if="!loading && !loadError" role="status" :class="{ 'head__dirty': dirty.size }">
          {{ saving ? '保存中…' : !dirty.size ? '已保存' : saveFailed ? '保存失败，请重试' : dirty.size + ' 项未保存' }}
        </span>
        <button ref="saveButton" class="button button--sm button--primary" type="button"
          aria-keyshortcuts="Control+s Meta+s" title="保存（Ctrl / ⌘ + S）"
          :disabled="saving || !dirty.size || loading || !!loadError" @click="save">
          {{ saving ? '保存中…' : '保存' }}
        </button>
      </div>
    </PageHeader>

    <PageState v-if="loading" kind="loading" title="正在加载站点设置" />
    <PageState
      v-else-if="loadError"
      kind="error"
      title="设置加载失败"
      :description="loadError"
      action-label="重试"
      @action="load(false)"
    />

    <template v-else>
      <!-- 外观 -->
      <section class="panel">
        <h2 class="panel__title">外观</h2>
        <p class="panel__desc">
          背景图与主色改动会<strong>即时预览</strong>，满意后再点保存。
        </p>

        <div class="bg-preview">
          <div class="bg-preview__box">
            <!-- 模糊只作用在这一层：早期把 filter 挂在 .bg-preview__box 上，
                 「未设置背景图」的提示文字跟着一起糊掉 -->
            <div
              class="bg-preview__layer"
              :style="{
                backgroundImage: theme.background_image
                  ? `url('${theme.background_image}')`
                  : 'none',
                filter: `blur(${Math.min(theme.background_blur, 12)}px)`,
              }"
            />
            <span v-if="!theme.background_image" class="bg-preview__empty">未设置背景图</span>
          </div>
          <div class="bg-preview__actions">
            <FileUploader
              accept="image/*"
              :disabled="uploading"
              :label="uploading ? '上传中…' : '上传背景图'"
              hint="JPG / PNG / WebP，长边不超过 2560"
              compact
              class="bg-preview__uploader"
              @select="onUpload"
            />
            <button
              v-if="theme.background_image"
              class="button button--sm"
              type="button"
              @click="clearBackground"
            >
              清除背景图
            </button>
          </div>
        </div>

        <label class="field">
          <span class="field__label">背景模糊：{{ theme.background_blur }}px</span>
          <input
            v-model.number="theme.background_blur"
            class="field__range"
            type="range"
            min="0"
            max="40"
            @input="onThemeChange"
          />
        </label>

        <label class="field">
          <span class="field__label">遮罩浓度：{{ theme.background_dim }}%（越高文字越清楚）</span>
          <input
            v-model.number="theme.background_dim"
            class="field__range"
            type="range"
            min="0"
            max="100"
            @input="onThemeChange"
          />
        </label>

        <p class="field__label">主色</p>
        <div class="presets">
          <button
            v-for="item in PRESET_ACCENTS"
            :key="item.label"
            class="preset"
            type="button"
            :class="{ 'is-active': theme.accent === item.accent }"
            @click="pickPreset(item)"
          >
            <span
              class="preset__swatch"
              :style="{ background: `linear-gradient(120deg, ${item.accent}, ${item.secondary})` }"
            ></span>
            {{ item.label }}
          </button>
        </div>

        <div class="colors">
          <label class="field field--inline">
            <span class="field__label">主色</span>
            <input
              :value="theme.accent ?? DEFAULT_ACCENT"
              class="field__color"
              type="color"
              @input="onAccentPicked($event, 'accent')"
            />
            <input
              v-model="theme.accent"
              class="field__input field__input--mono"
              type="text"
              placeholder="留空用默认"
              @input="onThemeChange"
            />
          </label>
          <label class="field field--inline">
            <span class="field__label">副色</span>
            <input
              :value="theme.accent_secondary ?? DEFAULT_ACCENT_SECONDARY"
              class="field__color"
              type="color"
              @input="onAccentPicked($event, 'accent_secondary')"
            />
            <input
              v-model="theme.accent_secondary"
              class="field__input field__input--mono"
              type="text"
              placeholder="留空用默认"
              @input="onThemeChange"
            />
          </label>
        </div>

        <p class="preview-bar" :style="{ background: accentPreview }">主色渐变预览</p>
      </section>

      <!-- 首页轮播与页脚社交链接 -->
      <section class="panel">
        <h2 class="panel__title">首页与页脚</h2>
        <p class="panel__desc">
          首页轮播按此顺序播放；页脚社交链接会出现在每一页底部。两项都可以留空。
        </p>

        <h3 class="field__label">首页轮播图（最多 10 张）</h3>
        <div v-if="heroImages.length" class="hero-list">
          <div v-for="(url, index) in heroImages" :key="url" class="hero-item">
            <img class="hero-item__img" :src="url" alt="" loading="lazy" />
            <div class="hero-item__ops">
              <span class="hero-item__no">{{ index + 1 }}</span>
              <button
                class="link"
                type="button"
                :disabled="index === 0"
                @click="moveHeroImage(index, -1)"
              >
                左移
              </button>
              <button
                class="link"
                type="button"
                :disabled="index === heroImages.length - 1"
                @click="moveHeroImage(index, 1)"
              >
                右移
              </button>
              <button class="link link--danger" type="button" @click="removeHeroImage(index)">
                移除
              </button>
            </div>
          </div>
        </div>
        <p v-else class="field__hint">还没有轮播图，首页会显示纯色背景。</p>
        <FileUploader
          class="uploader"
          accept="image/*"
          :disabled="heroUploading || heroImages.length >= 10"
          :label="heroUploading ? '上传中…' : '上传一张轮播图'"
          hint="建议 16:9 横图，单张不超过 5MB"
          compact
          @select="onHeroUpload"
        />

        <h3 class="field__label section-gap">页脚社交链接（最多 10 个）</h3>
        <div v-if="socialLinks.length" class="social-list">
          <div v-for="(link, index) in socialLinks" :key="index" class="social-item">
            <input
              v-model="link.name"
              class="input social-item__name"
              type="text"
              maxlength="32"
              placeholder="名称，如 GitHub"
              @input="onSocialChange"
            />
            <input
              v-model="link.url"
              class="input"
              type="text"
              maxlength="255"
              placeholder="https://… 或 mailto:…"
              @input="onSocialChange"
            />
            <button class="link link--danger" type="button" @click="removeSocialLink(index)">
              移除
            </button>
          </div>
        </div>
        <p v-else class="field__hint">还没有社交链接。</p>
        <button
          class="button button--sm"
          type="button"
          :disabled="socialLinks.length >= 10"
          @click="addSocialLink"
        >
          + 添加链接
        </button>
        <p class="field__hint">
          链接必须以 <code>http://</code> / <code>https://</code> 开头，邮箱可用
          <code>mailto:</code>。其他协议（如 <code>javascript:</code>）会被后端拒绝。
        </p>
      </section>

      <!-- 站点信息 -->
      <section class="panel">
        <h2 class="panel__title">站点信息</h2>
        <label class="field">
          <span class="field__label">站点名</span>
          <input
            v-model="form.site_name"
            class="field__input"
            type="text"
            maxlength="64"
            @input="mark('site_name')"
          />
        </label>
        <label class="field">
          <span class="field__label">签名 / 副标题</span>
          <input
            v-model="form.tagline"
            class="field__input"
            type="text"
            maxlength="255"
            @input="mark('tagline')"
          />
        </label>

        <div class="field">
          <span class="field__label">站点图标</span>
          <div class="icon-row">
            <span class="icon-preview" :class="{ 'icon-preview--empty': !form.favicon }">
              <img v-if="form.favicon" :src="form.favicon" alt="站点图标预览" />
              <span v-else>无</span>
            </span>
            <input
              v-model="form.favicon"
              class="field__input"
              type="text"
              placeholder="留空用浏览器默认图标"
              @input="mark('favicon')"
            />
            <FileUploader
              accept="image/png,image/svg+xml,image/x-icon,.ico"
              :disabled="faviconUploading"
              :label="faviconUploading ? '上传中…' : '上传图标'"
              compact
              class="icon-row__uploader"
              @select="onFaviconUpload"
            />
            <button v-if="form.favicon" class="button button--sm" type="button" @click="clearFavicon">
              清除
            </button>
          </div>
          <p class="field__hint field__hint--block">
            <strong>怎么填：</strong>浏览器标签页上显示的小图标。点「上传图标」选 PNG / SVG /
            ICO（建议<strong>正方形、32×32 或 64×64</strong>，透明底最佳），上传后自动填入
            <code>/uploads/…</code>；也可直接粘贴完整网址。留空则用浏览器默认图标。
          </p>
        </div>

        <label class="field">
          <span class="field__label">页脚文案</span>
          <input
            v-model="form.footer_text"
            class="field__input"
            type="text"
            maxlength="255"
            @input="mark('footer_text')"
          />
        </label>
        <label class="field">
          <span class="field__label">关于页内容（Markdown）</span>
          <textarea
            v-model="form.about_content"
            class="field__textarea"
            rows="8"
            @input="mark('about_content')"
          />
        </label>
      </section>

      <!-- 备案 -->
      <section class="panel">
        <h2 class="panel__title">备案信息</h2>
        <p class="panel__desc">
          填写后仅显示在页脚。ICP 与公安备案是两套独立的备案，按实际持有情况分别开启。
        </p>

        <label class="confirm">
          <input v-model="icp.enabled" type="checkbox" @change="mark('icp')" />
          <span>显示 ICP 备案号</span>
        </label>
        <div class="grid">
          <label class="field">
            <span class="field__label">备案号</span>
            <input
              v-model="icp.number"
              class="field__input"
              type="text"
              placeholder="京ICP备00000000号"
              @input="mark('icp')"
            />
          </label>
          <label class="field">
            <span class="field__label">查询链接</span>
            <input
              v-model="icp.link"
              class="field__input"
              type="text"
              placeholder="https://beian.miit.gov.cn/"
              @input="mark('icp')"
            />
            <span class="field__hint">留空则用工信部备案系统首页。</span>
          </label>
        </div>

        <label class="confirm">
          <input v-model="police.enabled" type="checkbox" @change="mark('police')" />
          <span>显示公安备案</span>
        </label>
        <div class="grid">
          <label class="field">
            <span class="field__label">备案号</span>
            <input
              v-model="police.number"
              class="field__input"
              type="text"
              placeholder="京公网安备00000000号"
              @input="mark('police')"
            />
          </label>
          <label class="field">
            <span class="field__label">查询链接</span>
            <input
              v-model="police.link"
              class="field__input"
              type="text"
              placeholder="https://beian.mps.gov.cn/#/query/webSearch?code=…"
              @input="mark('police')"
            />
            <span class="field__hint">公安备案后台生成的查询链接，留空则不可点击。</span>
          </label>
        </div>

        <!-- 图标地址：这是个容易被问「怎么填」的字段，说明写在字段旁边 -->
        <div class="field">
          <span class="field__label">备案图标</span>
          <div class="icon-row">
            <span class="icon-preview" :class="{ 'icon-preview--empty': !police.icon }">
              <img v-if="police.icon" :src="police.icon" alt="备案图标预览" @error="iconError = true" />
              <span v-else>无</span>
            </span>
            <input
              v-model="police.icon"
              class="field__input"
              type="text"
              placeholder="留空则不显示图标"
              @input="
                () => {
                  iconError = false
                  mark('police')
                }
              "
            />
            <FileUploader
              accept="image/png,image/gif,image/webp,image/svg+xml"
              :disabled="iconUploading"
              :label="iconUploading ? '上传中…' : '上传图标'"
              compact
              class="icon-row__uploader"
              @select="onPoliceIconUpload"
            />
          </div>
          <p v-if="iconError" class="field__hint field__hint--error">
            这个地址加载不出图片，请检查是否是可公开访问的图片 URL。
          </p>
          <div class="field__hint field__hint--block">
            <strong>怎么填：</strong>这里填<strong>图片的网址</strong>（以
            <code>http</code> 开头）或本站上传后的<strong>路径</strong>（以
            <code>/uploads/</code> 开头），例如：<br />
            · 点右侧「上传图标」：上传后自动填入 <code>/uploads/…</code>，<strong>推荐</strong>；<br />
            · 公安备案平台提供的官方图标地址：直接粘贴完整网址；<br />
            · 留空：只显示备案号文字，不显示图标。<br />
            <strong>尺寸建议</strong>：正方形容器里按 1rem × 1rem 最小缩放显示，
            建议用 32×32 或 64×64 的 PNG / SVG，透明底最佳。
          </div>
        </div>
      </section>

      <!-- 数据库自我规整：内置定时巡检 + 随时手动触发，不依赖外部 cron -->
      <section v-if="maintenance" class="panel">
        <div class="maint__head">
          <div class="maint__info">
            <h2 class="panel__title">数据库自我规整</h2>
            <p class="panel__desc maint__desc">
              {{
                maintenance.enabled
                  ? `内置后台调度已启用（每 ${maintenance.interval_hours} 小时自动运行），自动清理过期会话/挑战/令牌、过期抓拍与孤儿上传文件，并刷新 InnoDB 索引统计。`
                  : '内置自动巡检已关闭（DB_MAINTENANCE_INTERVAL_HOURS=0），仍可随时手动触发。'
              }}
            </p>
          </div>
          <button
            class="button button--sm maint__btn"
            type="button"
            :disabled="runningMaintenance"
            @click="triggerMaintenance"
          >
            {{ runningMaintenance ? '规整中…' : '立即规整' }}
          </button>
        </div>

        <div class="maint__stats">
          <div class="maint__stat">
            <span class="maint__val mono">{{ maintenance.table_count }}</span>
            <span class="maint__label">数据表</span>
          </div>
          <div class="maint__stat">
            <span class="maint__val mono">{{ maintenance.total_rows }}</span>
            <span class="maint__label">估算行数</span>
          </div>
          <div class="maint__stat">
            <span class="maint__val mono">
              {{ formatBytes(maintenance.data_bytes + maintenance.index_bytes) }}
            </span>
            <span class="maint__label">数据 + 索引</span>
          </div>
          <div class="maint__stat">
            <span class="maint__val mono">{{ formatBytes(maintenance.free_bytes) }}</span>
            <span class="maint__label">可复用空洞</span>
          </div>
        </div>

        <p v-if="maintenance.last_run && !maintenance.last_run.skipped" class="field__hint">
          最近一次规整（{{ maintenance.last_run.trigger === 'manual' ? '手动' : '自动' }}）：
          清理过期会话 {{ maintenance.last_run.expired_sessions ?? 0 }}、2FA 令牌
          {{ maintenance.last_run.expired_pending_tokens ?? 0 }}、Passkey 挑战
          {{ maintenance.last_run.expired_passkey_challenges ?? 0 }}、抓拍
          {{ maintenance.last_run.purged_snapshots ?? 0 }}、孤儿文件
          {{ maintenance.last_run.purged_orphan_files ?? 0 }}，刷新
          {{ maintenance.last_run.analyzed_tables ?? 0 }} 张表统计。
        </p>
      </section>
    </template>

    <!-- 吸底保存栏：页面很长，只靠顶部按钮会让「改完底部内容」的人找不到保存 -->
    <div v-if="dirty.size" class="savebar">
      <span class="savebar__count">{{ dirty.size }} 项未保存</span>
      <button class="button button--sm" type="button" :disabled="saving" @click="discardChanges">
        放弃改动
      </button>
      <button
        class="button button--sm button--primary"
        type="button"
        :disabled="saving"
        @click="save"
      >
        {{ saving ? '保存中…' : '保存' }}
      </button>
    </div>
  </ContentPage>
</template>

<style scoped>
.head__actions {
  display: flex;
  align-items: center;
  gap: 0.75rem;
}

.maint__head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 1rem;
  margin-bottom: 0.9rem;
}

.maint__info {
  flex: 1;
  min-width: 0;
}

.maint__desc {
  margin-bottom: 0;
}

.maint__btn {
  flex-shrink: 0;
}

.maint__stats {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 0.75rem;
  margin: 0 0 0.75rem;
}

@media (max-width: 48rem) {
  .maint__head {
    flex-wrap: wrap;
  }

  .maint__stats {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}

.maint__stat {
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
  padding: 0.65rem 0.85rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-sm);
  background: var(--color-input);
}

.maint__val {
  font-size: var(--text-lg);
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}

.maint__label {
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}

.head__dirty {
  font-size: 0.75rem;
  color: var(--color-warn);
}

.panel {
  margin-bottom: 1.25rem;
  padding: 1rem 1.1rem 1.2rem;
}

.panel__title {
  margin: 0 0 0.4rem;
  font-size: 1rem;
  font-weight: 600;
}

.panel__desc {
  margin: 0 0 1rem;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
}

.bg-preview {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 1rem;
  margin-bottom: 1rem;
}

.bg-preview__box {
  position: relative;
  display: flex;
  align-items: center;
  justify-content: center;
  width: 12rem;
  height: 6.75rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background-color: var(--color-bg);
  overflow: hidden;
}

/* 背景单独一层：blur 只糊它，上面的提示文字保持清晰。
   稍微放大一点（scale）避免模糊后边缘露出底色。 */
.bg-preview__layer {
  position: absolute;
  inset: -8%;
  background-size: cover;
  background-position: center;
}

.bg-preview__empty {
  position: relative;
  z-index: 1;
}

.bg-preview__empty {
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.bg-preview__actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.6rem;
}

.field {
  display: flex;
  flex-direction: column;
  gap: 0.35rem;
  margin-bottom: 0.9rem;
}

.field--inline {
  flex-direction: row;
  align-items: center;
  gap: 0.5rem;
}

/* 标签必须禁止收缩并禁止换行。
   改版后输入框改为 flex:1 撑满剩余宽度，若标签可收缩，两字标签（「主色」）
   会被压成每行一个字，看起来像竖排。 */
.field--inline .field__label {
  flex-shrink: 0;
  white-space: nowrap;
}

.field--inline .field__input {
  flex: 1;
  min-width: 0;
}

.field__label {
  font-size: 0.8125rem;
}

.field__range {
  width: 100%;
  accent-color: var(--color-accent);
}

/* 输入框与文本域的视觉**全部**由全局基础组件层提供（`.input` / `.field__input` /
   `.field__textarea`）。组件内不再声明任何同名视觉：scoped 特异性高于全局，
   在这里重写 font-size 之类会悄悄盖掉基础层，让同一控件在不同页面长相不一致。 */

.field__input--mono {
  font-family: var(--font-mono);
}

.field__color {
  width: 2.5rem;
  height: 2rem;
  padding: 0;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: transparent;
  cursor: pointer;
}

.presets {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
  margin-bottom: 1rem;
}

.preset {
  display: inline-flex;
  align-items: center;
  gap: 0.45rem;
  padding: 0.35rem 0.7rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-pill);
  background: transparent;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
  cursor: pointer;
}

.preset.is-active {
  border-color: var(--color-accent);
  color: var(--color-text);
}

.preset__swatch {
  width: 0.9rem;
  height: 0.9rem;
  border-radius: 50%;
}

.colors {
  display: flex;
  flex-wrap: wrap;
  gap: 1.25rem;
}

/* 主色 / 副色各占一半，空间不足时整行换行（而不是把内部元素压扁） */
.colors > .field--inline {
  flex: 1 1 16rem;
}

/* 渐变条只用于确认色相，不需要占满整行——占满时它比表单本身更抢眼 */
.preview-bar {
  max-width: 32rem;
  margin: 1rem 0 0;
  padding: 0.4rem;
  border-radius: var(--radius-sm);
  font-size: 0.75rem;
  color: var(--color-on-accent);
  text-align: center;
  font-weight: 600;
}

.grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(12rem, 1fr));
  gap: 0.6rem;
  margin-bottom: 1rem;
}

.confirm {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  margin-bottom: 0.7rem;
  font-size: 0.875rem;
  color: var(--color-text-muted);
}

/* ---------- 首页轮播 ---------- */
.hero-list {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(11rem, 1fr));
  gap: 0.75rem;
  margin-bottom: 0.75rem;
}

.hero-item {
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  overflow: hidden;
  background: var(--color-surface-soft);
}

.hero-item__img {
  display: block;
  width: 100%;
  aspect-ratio: 16 / 9;
  object-fit: cover;
  background: var(--color-input);
}

.hero-item__ops {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.5rem;
  padding: 0.35rem 0.5rem;
  font-size: var(--text-xs);
}

.hero-item__no {
  color: var(--color-text-dim);
  font-variant-numeric: tabular-nums;
}

.uploader {
  margin-bottom: 1rem;
}

.section-gap {
  display: block;
  margin-top: 1.25rem;
}

/* ---------- 社交链接 ---------- */
.social-list {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
  margin-bottom: 0.6rem;
}

.social-item {
  display: grid;
  grid-template-columns: minmax(6rem, 10rem) 1fr auto;
  align-items: center;
  gap: 0.5rem;
}

/* ---------- 吸底保存栏 ---------- */
.savebar {
  position: sticky;
  bottom: 0;
  z-index: var(--z-nav, 40);
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: flex-end;
  gap: 0.6rem;
  margin-top: 1rem;
  padding: 0.7rem 1rem;
  border: 1px solid var(--color-accent-border);
  border-radius: var(--radius);
  background: var(--color-surface-elevated);
  box-shadow: 0 -6px 24px rgba(0, 0, 0, 0.35);
}

.savebar__count {
  margin-right: auto;
  font-size: var(--text-sm);
  color: var(--color-warn);
}

@media (max-width: 40rem) {
  .social-item {
    grid-template-columns: 1fr auto;
  }

  .social-item__name {
    grid-column: 1 / -1;
  }
}
</style>
