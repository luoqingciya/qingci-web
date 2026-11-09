<script setup lang="ts">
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

import { fetchSiteConfig, updateSiteConfig } from '../../api/home'
import { uploadFile } from '../../api/upload'
import type { SiteConfig, SiteTheme } from '../../api/types'
import AdminNav from '../../components/AdminNav.vue'
import ContentPage from '../../components/ContentPage.vue'
import FileUploader from '../../components/FileUploader.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { useSiteStore } from '../../stores/site'
import { applyThemeVars, buildThemePatch, buildThemeVars } from '../../utils/theme'
import { useToast } from '../../composables/useToast'

const site = useSiteStore()
const toast = useToast()

const loading = ref(true)
const saving = ref(false)
const uploading = ref(false)
const error = ref<string | null>(null)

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

const DEFAULT_ACCENT = '#d3bc8e'
const DEFAULT_ACCENT_SECONDARY = '#f4ead0'
/** 与 utils/theme.ts 的 GRADIENT_MID 保持一致（预览要与实际渲染同一公式） */
const GRADIENT_MID = '#e8d8ae'
const PRESET_ACCENTS: { label: string; accent: string; secondary: string }[] = [
  { label: '原神金 · 浅金', accent: '#d3bc8e', secondary: '#f4ead0' },
  { label: '暖橙 · 金', accent: '#ffb178', secondary: '#d3bc8e' },
  { label: '樱粉 · 天青', accent: '#ff9ec7', secondary: '#7fd7ff' },
  { label: '薄荷 · 天青', accent: '#7ee7c7', secondary: '#7fd7ff' },
]

/* 预览必须用与 `utils/theme.ts` 相同的三色公式。
   此前这里只拼两端色，而实际渲染是三色——用户看到的预览和保存后的效果不一致。 */
const accentPreview = computed(
  () =>
    `linear-gradient(120deg, ${theme.accent || DEFAULT_ACCENT} 0%, ${GRADIENT_MID} 48%, ${
      theme.accent_secondary || DEFAULT_ACCENT_SECONDARY
    } 100%)`,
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

function onThemeChange(): void {
  mark('theme')
  applyPreview()
}

async function onUpload(files: File[]): Promise<void> {
  const file = files[0]
  if (!file) return
  uploading.value = true
  error.value = null
  try {
    const result = await uploadFile(file, 'site_background')
    theme.background_image = result.url
    mark('theme')
    applyPreview()
    toast.success('背景图已上传，记得保存')
  } catch (err) {
    error.value = err instanceof Error ? err.message : '上传失败'
  } finally {
    uploading.value = false
  }
}

async function onPoliceIconUpload(files: File[]): Promise<void> {
  const file = files[0]
  if (!file) return
  iconUploading.value = true
  error.value = null
  try {
    // `beian_icon` 场景属 RAW：**不转 WebP**，保留 PNG/SVG 原样
    // （公安备案图标有官方样式，重编码可能失真）。
    const result = await uploadFile(file, 'beian_icon')
    police.icon = result.url
    iconError.value = false
    mark('police')
    toast.success('图标已上传，记得保存')
  } catch (err) {
    error.value = err instanceof Error ? err.message : '图标上传失败'
  } finally {
    iconUploading.value = false
  }
}

async function onFaviconUpload(files: File[]): Promise<void> {
  const file = files[0]
  if (!file) return
  faviconUploading.value = true
  error.value = null
  try {
    // `site_icon` 属 RAW：png / svg / ico 原样保存，不转 WebP
    // ——部分浏览器不认 WebP 格式的 favicon
    const result = await uploadFile(file, 'site_icon')
    form.favicon = result.url
    mark('favicon')
    toast.success('图标已上传，记得保存')
  } catch (err) {
    error.value = err instanceof Error ? err.message : '图标上传失败'
  } finally {
    faviconUploading.value = false
  }
}

function clearFavicon(): void {
  form.favicon = ''
  mark('favicon')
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
      error.value = result.error
      return
    }
    payload.theme = result.patch
  }

  saving.value = true
  error.value = null
  try {
    const next: SiteConfig = await updateSiteConfig(payload)
    site.setConfig(next)
    fill(next)
    toast.success('已保存')
  } catch (err) {
    error.value = err instanceof Error ? err.message : '保存失败'
  } finally {
    saving.value = false
  }
}

function fill(config: SiteConfig): void {
  form.site_name = config.site_name
  form.tagline = config.tagline ?? ''
  form.favicon = config.favicon ?? ''
  form.footer_text = config.footer_text ?? ''
  Object.assign(theme, config.theme)
  icp.enabled = config.icp_enabled
  icp.number = config.icp_number ?? ''
  icp.link = config.icp_link ?? ''
  police.enabled = config.police_enabled
  police.number = config.police_number ?? ''
  police.link = config.police_link ?? ''
  police.icon = config.police_icon ?? ''
  dirty.value = new Set()
}

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    // 关于内容不在公开配置里，需要单独取
    const [config, about] = await Promise.all([
      fetchSiteConfig(),
      import('../../api/home').then((mod) => mod.fetchAbout()),
    ])
    fill(config)
    form.about_content = about.about_content
  } catch (err) {
    error.value = err instanceof Error ? err.message : '加载失败'
  } finally {
    loading.value = false
  }
}

onMounted(() => {
  setPageMeta({ title: '站点设置' })
  void load()
})

onUnmounted(() => {
  // 离开页面时把预览撤掉，回到已保存的外观
  applyThemeVars(buildThemeVars(site.config?.theme))
})
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <div class="head">
      <h1 class="title">站点设置</h1>
      <div class="head__actions">
        <span v-if="dirty.size" class="head__dirty">{{ dirty.size }} 项未保存</span>
        <button class="button button--sm button--primary" type="button" :disabled="saving" @click="save">
          {{ saving ? '保存中…' : '保存' }}
        </button>
      </div>
    </div>

    <p v-if="error" class="hint hint--error">{{ error }}</p>
    <p v-if="loading" class="hint">加载中…</p>

    <template v-else>
      <!-- 外观 -->
      <section class="panel">
        <h2 class="panel__title">外观</h2>
        <p class="panel__desc">
          背景图与主色改动会<strong>即时预览</strong>，满意后再点保存。
        </p>

        <div class="bg-preview">
          <div
            class="bg-preview__box"
            :style="{
              backgroundImage: theme.background_image ? `url('${theme.background_image}')` : 'none',
              filter: `blur(${Math.min(theme.background_blur, 12)}px)`,
            }"
          >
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
              class="button button--sm button--sm"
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

        <label class="confirm">
          <input
            v-model="theme.background_fixed"
            type="checkbox"
            @change="onThemeChange"
          />
          <span>背景固定（滚动时不动）</span>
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
              v-model="theme.accent"
              class="field__color"
              type="color"
              @input="onThemeChange"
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
              v-model="theme.accent_secondary"
              class="field__color"
              type="color"
              @input="onThemeChange"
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
            <button v-if="form.favicon" class="button button--sm button--sm" type="button" @click="clearFavicon">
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
            <strong>怎么填：</strong>这里填**图片的网址**（以
            <code>http</code> 开头）或本站上传后的**路径**（以
            <code>/uploads/</code> 开头），例如：<br />
            · 点右侧「上传图标」：上传后自动填入 <code>/uploads/…</code>，<strong>推荐</strong>；<br />
            · 公安备案平台提供的官方图标地址：直接粘贴完整网址；<br />
            · 留空：只显示备案号文字，不显示图标。<br />
            <strong>尺寸建议</strong>：正方形容器里按 1rem × 1rem 最小缩放显示，
            建议用 32×32 或 64×64 的 PNG / SVG，透明底最佳。
          </div>
        </div>
      </section>
    </template>
  </ContentPage>
</template>

<style scoped>
.head__actions {
  display: flex;
  align-items: center;
  gap: 0.75rem;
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
  display: flex;
  align-items: center;
  justify-content: center;
  width: 12rem;
  height: 6.75rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background-color: var(--color-bg);
  background-size: cover;
  background-position: center;
  overflow: hidden;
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
  color: #2a2418;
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

</style>
