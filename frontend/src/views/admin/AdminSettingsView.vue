<script setup lang="ts">
import AdminTabBar from '../../components/AdminTabBar.vue'
import { Globe2, Palette, PanelsTopLeft, Blocks, BookOpen, PanelBottom, Check, Save } from '@lucide/vue'
import { moveTabFocus } from '../../utils/tabKeys'
import ConfigReview from '../../components/ConfigReview.vue'
/**
 * 所有分栏共享改动追踪、顶部保存栏及 Ctrl/⌘+S 快捷键：
 * - 外观修改即时预览（离开页面或放弃改动时自动回滚到已保存主题）；
 * - 站点配置与模块开关分别保存，失败时保留对应草稿；
 * - Tab 与 `?tab=` 查询参数双向同步，刷新页面保持当前位置。
 */
import { computed, onMounted, onUnmounted, reactive, ref } from 'vue'
import { onBeforeRouteLeave, useRoute, useRouter } from 'vue-router'

import { fetchAbout, updateSiteConfig } from '../../api/home'
import {
  updatePlatformModules,
  type ModuleBoolKey,
  type PlatformModules,
} from '../../api/platform'
import { homeWidgets, WIDGET_LABELS } from '../../utils/homeWidgets'
import type { SiteConfig, SiteTheme } from '../../api/types'
import { uploadFile } from '../../api/upload'
import ContentPage from '../../components/ContentPage.vue'
import PageHeader from '../../components/PageHeader.vue'
import PageState from '../../components/PageState.vue'
import { settingsSections as TABS, settingsTab, type SettingsTab } from '../../components/settings/sections'
import SettingsAboutTab from '../../components/settings/SettingsAboutTab.vue'
import SettingsAppearanceTab from '../../components/settings/SettingsAppearanceTab.vue'
import SettingsFooterTab from '../../components/settings/SettingsFooterTab.vue'
import SettingsGeneralTab from '../../components/settings/SettingsGeneralTab.vue'
import SettingsHomeTab from '../../components/settings/SettingsHomeTab.vue'
import SettingsModulesTab from '../../components/settings/SettingsModulesTab.vue'
import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
import { useSaveShortcut } from '../../composables/useSaveShortcut'
import { useToast } from '../../composables/useToast'
import { useSiteStore } from '../../stores/site'
import {
  DEFAULT_ACCENT,
  DEFAULT_ACCENT_SECONDARY,
  applyThemeVars,
  buildThemePatch,
  buildThemeVars,
} from '../../utils/theme'

const tabIcons = { general: Globe2, appearance: Palette, home: PanelsTopLeft, about: BookOpen, footer: PanelBottom, modules: Blocks }

const route = useRoute()
const router = useRouter()
const site = useSiteStore()
const toast = useToast()
const dialog = useDialog()
const review = ref<InstanceType<typeof ConfigReview>>()

const activeTab = computed(() => settingsTab(route.query.tab))

function selectTab(tab: SettingsTab): void {
  void router.replace({ query: { ...route.query, tab }, hash: route.hash })
}

const loading = ref(true)
const loadError = ref<string | null>(null)
const saving = ref(false)
const saveFailed = ref(false)
const justSaved = ref(false)
let savedTimer: ReturnType<typeof setTimeout> | undefined
const saveButton = ref<HTMLButtonElement | null>(null)
useSaveShortcut(saveButton)

const uploading = ref(false)
const heroUploading = ref(false)
const iconUploading = ref(false)
const iconError = ref(false)
const faviconUploading = ref(false)
const hasUpload = computed(() => uploading.value || heroUploading.value || iconUploading.value || faviconUploading.value)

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

const widgets = ref(homeWidgets())
const heroImages = ref<string[]>([])
const socialLinks = ref<{ name: string; url: string }[]>([])
const icp = reactive({ enabled: false, number: '', link: '' })
const police = reactive({ enabled: false, number: '', link: '', icon: '' })

const platformMods = reactive<PlatformModules>({ ...site.modules })
const savedModulesSnapshot = ref<PlatformModules>({ ...platformMods })

const dirty = ref(new Set<string>())
function mark(field: string): void {
  const next = new Set(dirty.value)
  next.add(field)
  dirty.value = next
}

function tabHasDirty(tab: (typeof TABS)[number]): boolean {
  return tab.fields.some((f) => dirty.value.has(f))
}

const PRESET_ACCENTS: { label: string; accent: string; secondary: string }[] = [
  { label: '原神金 · 浅金', accent: DEFAULT_ACCENT, secondary: DEFAULT_ACCENT_SECONDARY },
  { label: '暖橙 · 金', accent: '#ffb178', secondary: '#d3bc8e' },
  { label: '樱粉 · 天青', accent: '#ff9ec7', secondary: '#7fd7ff' },
  { label: '薄荷 · 天青', accent: '#7ee7c7', secondary: '#7fd7ff' },
]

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

function onThemeChange(): void {
  mark('theme')
  applyPreview()
}

function pickPreset(item: { accent: string; secondary: string }): void {
  theme.accent = item.accent
  theme.accent_secondary = item.secondary
  onThemeChange()
}

function clearBackground(): void {
  theme.background_image = null
  onThemeChange()
}

function onAccentPicked(event: Event, key: 'accent' | 'accent_secondary'): void {
  theme[key] = (event.target as HTMLInputElement).value
  onThemeChange()
}

async function onUploadBg(files: File[]): Promise<void> {
  const file = files[0]
  if (!file) return
  uploading.value = true
  try {
    const result = await uploadFile(file, 'site_background')
    theme.background_image = result.url
    onThemeChange()
    toast.success('背景图已上传，记得保存')
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '上传失败')
  } finally {
    uploading.value = false
  }
}

async function onUploadFavicon(files: File[]): Promise<void> {
  const file = files[0]
  if (!file) return
  faviconUploading.value = true
  try {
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

async function onUploadPoliceIcon(files: File[]): Promise<void> {
  const file = files[0]
  if (!file) return
  iconUploading.value = true
  try {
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

function onPoliceIconInput(): void {
  iconError.value = false
  mark('police')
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

function moveHeroImage(index: number, delta: number): void {
  const target = index + delta
  if (target < 0 || target >= heroImages.value.length) return
  const next = [...heroImages.value]
  ;[next[index], next[target]] = [next[target], next[index]]
  heroImages.value = next
  mark('hero_images')
}

function removeHeroImage(index: number): void {
  heroImages.value = heroImages.value.filter((_, position) => position !== index)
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

function onUpdateHomeMode(mode: 'classic' | 'portal'): void {
  if (platformMods.home_mode === mode) return
  platformMods.home_mode = mode
  mark('home_mode')
}

function onToggleModule(key: ModuleBoolKey, value: boolean): void {
  platformMods[key] = value
  mark('modules')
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
  const { home_widgets, ...appearance } = config.theme
  widgets.value = homeWidgets(home_widgets)
  Object.assign(theme, appearance)
  icp.enabled = config.icp_enabled
  icp.number = config.icp_number ?? ''
  icp.link = config.icp_link ?? ''
  police.enabled = config.police_enabled
  police.number = config.police_number ?? ''
  police.link = config.police_link ?? ''
  police.icon = config.police_icon ?? ''
  iconError.value = false
  applyPreview()
}

function snapshot() {
  const selected = widgets.value.map(key => WIDGET_LABELS[key]).join('、') || '全部关闭'
  return JSON.parse(JSON.stringify({
    ...form, theme, home_widgets: selected, hero_images: heroImages.value, social_links: socialLinks.value, icp, police,
  })) as Record<string, unknown>
}
let savedSite: Record<string,unknown> = {}

async function load(): Promise<void> {
  loading.value = true
  loadError.value = null
  try {
    const [config, about, mods] = await Promise.all([
      site.load(true),
      fetchAbout(),
      site.refreshModules(),
    ])
    if (!config) throw new Error(site.error || '站点配置加载失败')
    fill(config)
    form.about_content = about.about_content
    Object.assign(platformMods, mods)
    savedModulesSnapshot.value = { ...mods }
    savedSite = snapshot()
    dirty.value = new Set()
    saveFailed.value = false
  } catch (err) {
    loadError.value = err instanceof Error ? err.message : '加载失败'
  } finally {
    loading.value = false
  }
}

async function save(): Promise<void> {
  if (saving.value || loading.value || loadError.value || hasUpload.value) return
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
    if (trimmed.some((link) => Boolean(link.name) !== Boolean(link.url))) {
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
    const result = buildThemePatch(theme)
    if (result.error) {
      toast.error(result.error)
      return
    }
    payload.theme = result.patch
  }

  if (fields.has('home_widgets')) {
    payload.theme = { ...(payload.theme as Partial<SiteTheme>), home_widgets: [...widgets.value] }
  }

  const needModulesSave = fields.has('modules') || fields.has('home_mode')
  const needSiteSave = Object.keys(payload).length > 0

  const before = { ...savedSite, ...savedModulesSnapshot.value }
  const after = { ...snapshot(), ...platformMods }
  if (!await review.value?.review(before, after)) return
  saveFailed.value = false
  saving.value = true
  try {
    const remaining = new Set(fields)
    const tasks: Promise<void>[] = []
    if (needSiteSave) {
      tasks.push(
        updateSiteConfig(payload).then((next) => {
          site.setConfig(next)
          fill(next)
          savedSite = snapshot()
          for (const key of fields) {
            if (key !== 'modules' && key !== 'home_mode') remaining.delete(key)
          }
        }),
      )
    }
    if (needModulesSave) {
      tasks.push(
        updatePlatformModules({ ...platformMods }).then((saved) => {
          Object.assign(platformMods, saved)
          savedModulesSnapshot.value = { ...saved }
          site.setModules(saved)
          remaining.delete('modules')
          remaining.delete('home_mode')
        }),
      )
    }
    // 两个接口独立提交。等全部结束后再开放编辑，只重试尚未保存的分组。
    const results = await Promise.allSettled(tasks)
    if (dirty.value === fields) dirty.value = remaining
    const failure = results.find(result => result.status === 'rejected')
    if (failure) throw failure.reason
    justSaved.value = true
    clearTimeout(savedTimer)
    savedTimer = setTimeout(() => { justSaved.value = false }, 2000)
    toast.success('设置已保存并生效')
  } catch (err) {
    saveFailed.value = true
    toast.error(err instanceof Error ? err.message : '保存失败')
  } finally {
    saving.value = false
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
  await load()
  if (!loadError.value) toast.success('已恢复为已保存的配置')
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
})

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
  clearTimeout(savedTimer)
  window.removeEventListener('beforeunload', beforeUnload)
  applyThemeVars(buildThemeVars(site.config?.theme))
})
</script>

<template>
  <ContentPage area="admin">
    <ConfigReview ref="review" />

    <PageHeader class="admin-sticky settings-head" title="站点设置">
      <div class="head__actions">
        <span
          v-if="!loading && !loadError"
          role="status"
          class="head__status"
          :class="{ 'is-dirty': dirty.size, 'is-err': saveFailed }"
        >
          <Check v-if="!dirty.size && !saving" :size="15" aria-hidden="true" />
          {{
            saving
              ? '保存中…'
              : !dirty.size
                ? '全部已保存'
                : saveFailed
                  ? '保存失败，请重试'
                  : `${dirty.size} 项未保存`
          }}
        </span>
        <button v-if="dirty.size" class="button button--sm" type="button" :disabled="saving || loading || hasUpload" @click="discardChanges">
          放弃改动
        </button>
        <button
          ref="saveButton"
          :class="{ 'is-saved': justSaved && !dirty.size }"
          class="button button--sm button--primary"
          type="button"
          aria-keyshortcuts="Control+s Meta+s"
          title="保存（Ctrl / ⌘ + S）"
          :disabled="saving || !dirty.size || loading || !!loadError || hasUpload"
          @click="save"
        >
          <component :is="justSaved && !dirty.size ? Check : Save" :size="16" aria-hidden="true" />
          {{ saving ? '保存中…' : justSaved && !dirty.size ? '保存成功' : '保存设置' }}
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
      @action="load"
    />

    <template v-else>
      <AdminTabBar class="form-tabs--compact settings-tabs" role="tablist" @keydown="moveTabFocus" aria-label="站点设置分组">
        <button
          v-for="tab in TABS"
          :key="tab.key"
          :id="'settings-tab-' + tab.key"
          aria-controls="settings-panel"
          class="form-tab"
          :aria-label="tab.label + (tabHasDirty(tab) ? '，有未保存改动' : '')"
          type="button"
          role="tab"
          :aria-selected="activeTab === tab.key"
          :tabindex="activeTab === tab.key ? 0 : -1"
          @click="selectTab(tab.key)"
        >
          <component :is="tabIcons[tab.key]" :size="16" aria-hidden="true" />
          <span class="full-label">{{ tab.label }}</span>
          <span class="short-label">{{ tab.short }}</span>
          <span v-if="tabHasDirty(tab)" class="tab-dot" aria-label="有未保存改动" />
        </button>
      </AdminTabBar>

      <div id="settings-panel" class="settings-panel" role="tabpanel" :aria-labelledby="'settings-tab-' + activeTab" :inert="saving" :aria-busy="saving">
        <SettingsGeneralTab
          v-show="activeTab === 'general'"
          :form="form"
          :favicon-uploading="faviconUploading"
          @mark="mark"
          @upload-favicon="onUploadFavicon"
          @clear-favicon="clearFavicon"
        />

        <SettingsAppearanceTab
          v-show="activeTab === 'appearance'"
          :theme="theme"
          :uploading="uploading"
          :accent-preview="accentPreview"
          :presets="PRESET_ACCENTS"
          @theme-change="onThemeChange"
          @upload-bg="onUploadBg"
          @clear-bg="clearBackground"
          @pick-preset="pickPreset"
          @accent-picked="onAccentPicked"
        />

        <SettingsHomeTab
          v-show="activeTab === 'home'"
          :home-mode="platformMods.home_mode"
          :widgets="widgets"
          @update-widgets="widgets = $event; mark('home_widgets')"
          :hero-images="heroImages"
          :hero-uploading="heroUploading"
          @update-home-mode="onUpdateHomeMode"
          @upload-hero="onHeroUpload"
          @move-hero="moveHeroImage"
          @remove-hero="removeHeroImage"
        />

        <SettingsAboutTab v-show="activeTab === 'about'" :form="form" @mark="mark" />

        <SettingsFooterTab
          v-show="activeTab === 'footer'"
          :form="form"
          :social-links="socialLinks"
          :icp="icp"
          :police="police"
          :icon-uploading="iconUploading"
          :icon-error="iconError"
          @mark="mark"
          @upload-police-icon="onUploadPoliceIcon"
          @police-icon-input="onPoliceIconInput"
          @police-icon-error="iconError = true"
          @add-social="addSocialLink"
          @remove-social="removeSocialLink"
          @social-change="mark('social_links')"
        />

        <SettingsModulesTab
          v-show="activeTab === 'modules'"
          :modules="platformMods"
          @toggle-module="onToggleModule"
        />
      </div>
    </template>
  </ContentPage>
</template>

<style scoped>
.head__actions {
  display: flex;
  align-items: center;
  gap: 0.75rem;
  flex-wrap:wrap;
}

.head__status {
  font-size: 0.78rem;
  color: var(--color-text-dim);
  white-space: nowrap;
  display:inline-flex; gap:.3rem; align-items:center;
}

.head__status.is-dirty {
  color: var(--color-warn);
}

.head__status.is-err {
  color: var(--color-danger);
}

.tab-dot {
  width: 0.42rem;
  height: 0.42rem;
  border-radius: 50%;
  background: var(--color-warn);
  box-shadow: 0 0 6px var(--color-warn);
}

.settings-panel {
  min-height: 18rem;
}

@media(max-width:44rem) {
  .settings-head :deep(.title) { font-size:1.3rem; }
  .tab-dot { position:absolute; top:.45rem; right:.35rem; }
}
@media(max-width:34rem) {
  .settings-tabs.form-tabs.form-tabs--compact { grid-template-columns:repeat(3,minmax(0,1fr)); grid-auto-flow:row; }
  .settings-tabs.form-tabs--compact .form-tab { flex-direction:row; gap:.45rem; }
  .head__status:not(.is-err) { position:absolute; width:1px; height:1px; overflow:hidden; clip-path:inset(50%); }
  .head__actions .button { padding-inline:.7rem; }
}
</style>
