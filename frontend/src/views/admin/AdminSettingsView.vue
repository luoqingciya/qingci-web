<script setup lang="ts">
import { moveTabFocus } from '../../utils/tabKeys'
import ConfigReview from '../../components/ConfigReview.vue'
/**
 * 站点设置中心（5 大分栏）：
 * 基础与品牌 / 外观与主题 / 首页与页脚 / 平台模块 / 备案与维护。
 *
 * 所有分栏共享同一套 dirty 追踪、顶部与吸底保存栏及 Ctrl/⌘+S 快捷键：
 * - 外观修改即时预览（离开页面或放弃改动时自动回滚到已保存主题）；
 * - 平台模块与首页形态由 Rust 网关持久化，其余配置由 FastAPI 持久化；
 * - Tab 与 `?tab=` 查询参数双向同步，刷新页面保持当前位置。
 */
import { computed, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { onBeforeRouteLeave, useRoute, useRouter } from 'vue-router'

import { fetchSiteConfig, updateSiteConfig } from '../../api/home'
import {
  fetchPlatformModules,
  updatePlatformModules,
  type PlatformModules,
} from '../../api/platform'
import type { SiteConfig, SiteTheme } from '../../api/types'
import { uploadFile } from '../../api/upload'
import {
  fetchMaintenanceStatus,
  runMaintenanceNow,
  type MaintenanceStatus,
} from '../../api/workspace'
import AdminNav from '../../components/AdminNav.vue'
import ContentPage from '../../components/ContentPage.vue'
import PageHeader from '../../components/PageHeader.vue'
import PageState from '../../components/PageState.vue'
import SettingsAppearanceTab from '../../components/settings/SettingsAppearanceTab.vue'
import SettingsComplianceTab from '../../components/settings/SettingsComplianceTab.vue'
import SettingsGeneralTab from '../../components/settings/SettingsGeneralTab.vue'
import SettingsHomeFooterTab from '../../components/settings/SettingsHomeFooterTab.vue'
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

type SettingsTab = 'general' | 'appearance' | 'home' | 'modules' | 'compliance'

type ModuleBoolKey =
  | 'enable_portal'
  | 'enable_blog'
  | 'enable_share'
  | 'enable_exam'
  | 'enable_tools'
  | 'enable_sites'

const TABS: { key: SettingsTab; label: string; fields: string[] }[] = [
  { key: 'general', label: '基础与品牌', fields: ['site_name', 'tagline', 'favicon', 'footer_text', 'about_content'] },
  { key: 'appearance', label: '外观与主题', fields: ['theme'] },
  { key: 'home', label: '首页与页脚', fields: ['home_mode', 'hero_images', 'social_links'] },
  { key: 'modules', label: '平台模块', fields: ['modules'] },
  { key: 'compliance', label: '备案与维护', fields: ['icp', 'police'] },
]

const VALID_TABS = new Set<SettingsTab>(TABS.map((t) => t.key))

const route = useRoute()
const router = useRouter()
const site = useSiteStore()
const toast = useToast()
const dialog = useDialog()
const review = ref<InstanceType<typeof ConfigReview>>()

function parseInitialTab(): SettingsTab {
  const q = String(route.query.tab ?? '')
  return VALID_TABS.has(q as SettingsTab) ? (q as SettingsTab) : 'general'
}

const activeTab = ref<SettingsTab>(parseInitialTab())

function selectTab(tab: SettingsTab): void {
  activeTab.value = tab
  void router.replace({ query: { ...route.query, tab } })
}

watch(
  () => route.query.tab,
  (val) => {
    const t = String(val ?? '')
    if (VALID_TABS.has(t as SettingsTab) && t !== activeTab.value) {
      activeTab.value = t as SettingsTab
    }
  },
)

const loading = ref(true)
const loadError = ref<string | null>(null)
const saving = ref(false)
const saveFailed = ref(false)
const saveButton = ref<HTMLButtonElement | null>(null)
useSaveShortcut(saveButton)

const uploading = ref(false)
const heroUploading = ref(false)
const iconUploading = ref(false)
const iconError = ref(false)
const faviconUploading = ref(false)
const maintenance = ref<MaintenanceStatus | null>(null)
const runningMaintenance = ref(false)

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

const heroImages = ref<string[]>([])
const socialLinks = ref<{ name: string; url: string }[]>([])
const icp = reactive({ enabled: false, number: '', link: '' })
const police = reactive({ enabled: false, number: '', link: '', icon: '' })

const platformMods = reactive<PlatformModules>({
  home_mode: 'classic',
  enable_blog: true,
  enable_share: true,
  enable_exam: true,
  enable_portal: true,
  enable_tools: true,
  enable_sites: true,
})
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

async function loadMaintenance(): Promise<void> {
  try {
    maintenance.value = await fetchMaintenanceStatus()
  } catch {
    // non-blocking
  }
}

async function loadPlatformMods(): Promise<void> {
  try {
    const mods = await fetchPlatformModules()
    Object.assign(platformMods, mods)
    savedModulesSnapshot.value = { ...mods }
    site.setModules(mods)
  } catch {
    // non-blocking
  }
}

async function triggerMaintenance(): Promise<void> {
  if (!await dialog.confirm({ title:'运行数据库规整', message:'将清理过期会话、过期快照与孤立文件，已清理的内容无法撤销。', tone:'danger', confirmText:'开始规整' })) return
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
  iconError.value = false
  applyPreview()
}

function snapshot() {
  return JSON.parse(JSON.stringify({ ...form, theme, hero_images:heroImages.value, social_links:socialLinks.value, icp, police })) as Record<string,unknown>
}
let savedSite: Record<string,unknown> = {}

async function load(silent = false): Promise<void> {
  if (!silent) loading.value = true
  loadError.value = null
  try {
    const [config, about] = await Promise.all([
      fetchSiteConfig(),
      import('../../api/home').then((mod) => mod.fetchAbout()),
    ])
    fill(config)
    form.about_content = about.about_content
    savedSite = snapshot()
    dirty.value = new Set()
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

async function save(): Promise<void> {
  if (saving.value) return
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

  const needModulesSave = fields.has('modules') || fields.has('home_mode')
  const needSiteSave = Object.keys(payload).length > 0

  const before = { ...savedSite, ...savedModulesSnapshot.value }
  const after = { ...snapshot(), ...platformMods }
  if (!await review.value?.review(before, after)) return
  saveFailed.value = false
  saving.value = true
  try {
    const tasks: Promise<void>[] = []
    if (needSiteSave) {
      tasks.push(
        updateSiteConfig(payload).then((next) => {
          site.setConfig(next)
          fill(next)
          savedSite = snapshot()
        }),
      )
    }
    if (needModulesSave) {
      tasks.push(
        updatePlatformModules({ ...platformMods }).then((saved) => {
          Object.assign(platformMods, saved)
          savedModulesSnapshot.value = { ...saved }
          site.setModules(saved)
        }),
      )
    }
    await Promise.all(tasks)
    if (dirty.value === fields) dirty.value = new Set()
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
  Object.assign(platformMods, savedModulesSnapshot.value)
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
  void loadPlatformMods()
  void loadMaintenance()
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
  window.removeEventListener('beforeunload', beforeUnload)
  applyThemeVars(buildThemeVars(site.config?.theme))
})
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />
    <ConfigReview ref="review" />

    <PageHeader class="admin-sticky" title="站点设置" subtitle="统一管理站点品牌、主题外观、首页布局、功能模块及备案维护">
      <div class="head__actions">
        <span
          v-if="!loading && !loadError"
          role="status"
          class="head__status"
          :class="{ 'is-dirty': dirty.size, 'is-err': saveFailed }"
        >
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
        <button
          ref="saveButton"
          class="button button--sm button--primary"
          type="button"
          aria-keyshortcuts="Control+s Meta+s"
          title="保存（Ctrl / ⌘ + S）"
          :disabled="saving || !dirty.size || loading || !!loadError"
          @click="save"
        >
          {{ saving ? '保存中…' : '保存设置' }}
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
      <div class="settings-tabs" role="tablist" @keydown="moveTabFocus" aria-label="站点设置分组">
        <button
          v-for="tab in TABS"
          :key="tab.key"
          class="settings-tab"
          :class="{ 'is-active': activeTab === tab.key }"
          type="button"
          role="tab"
          :aria-selected="activeTab === tab.key"
          :tabindex="activeTab === tab.key ? 0 : -1"
          @click="selectTab(tab.key)"
        >
          <span>{{ tab.label }}</span>
          <span v-if="tabHasDirty(tab)" class="tab-dot" aria-label="有未保存改动" />
        </button>
      </div>

      <div class="settings-panel">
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

        <SettingsHomeFooterTab
          v-show="activeTab === 'home'"
          :home-mode="platformMods.home_mode"
          :hero-images="heroImages"
          :hero-uploading="heroUploading"
          :social-links="socialLinks"
          @update-home-mode="onUpdateHomeMode"
          @upload-hero="onHeroUpload"
          @move-hero="moveHeroImage"
          @remove-hero="removeHeroImage"
          @add-social="addSocialLink"
          @remove-social="removeSocialLink"
          @social-change="mark('social_links')"
        />

        <SettingsModulesTab
          v-show="activeTab === 'modules'"
          :modules="platformMods"
          @toggle-module="onToggleModule"
        />

        <SettingsComplianceTab
          :active="activeTab === 'compliance'"
          v-show="activeTab === 'compliance'"
          :icp="icp"
          :police="police"
          :icon-uploading="iconUploading"
          :icon-error="iconError"
          :maintenance="maintenance"
          :running-maintenance="runningMaintenance"
          @mark="mark"
          @upload-police-icon="onUploadPoliceIcon"
          @police-icon-input="onPoliceIconInput"
          @police-icon-error="iconError = true"
          @trigger-maintenance="triggerMaintenance"
        />
      </div>
    </template>

    <div v-if="dirty.size" class="savebar">
      <span class="savebar__dot" aria-hidden="true" />
      <span class="savebar__count">{{ dirty.size }} 项未保存改动（Ctrl / ⌘ + S 快速保存）</span>
      <button class="button button--sm" type="button" :disabled="saving" @click="discardChanges">
        放弃改动
      </button>
      <button
        class="button button--sm button--primary"
        type="button"
        :disabled="saving"
        @click="save"
      >
        {{ saving ? '保存中…' : '保存改动' }}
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

.head__status {
  font-size: 0.78rem;
  color: var(--color-text-dim);
  white-space: nowrap;
}

.head__status.is-dirty {
  color: var(--color-warn);
}

.head__status.is-err {
  color: var(--color-danger);
}

/* 分栏导航：分段胶囊条 */
.settings-tabs {
  display: flex;
  flex-wrap: nowrap;
  gap: 0.35rem;
  width: fit-content;
  max-width: 100%;
  margin: 0 0 1.25rem;
  padding: 0.3rem;
  overflow-x: auto;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-pill);
  background: var(--color-surface);
  scrollbar-width: none;
}

.settings-tabs::-webkit-scrollbar {
  display: none;
}

.settings-tab {
  position: relative;
  display: inline-flex;
  align-items: center;
  gap: 0.42rem;
  padding: 0.45rem 1.05rem;
  border: 1px solid transparent;
  border-radius: var(--radius-pill);
  background: transparent;
  color: var(--color-text-muted);
  font-size: 0.84rem;
  font-weight: 500;
  white-space: nowrap;
  cursor: pointer;
  transition: color 0.16s ease, background-color 0.16s ease, border-color 0.16s ease;
}

.settings-tab:hover {
  color: var(--color-text);
  background: var(--color-hover);
}

.settings-tab.is-active {
  border-color: var(--color-accent-border);
  background: var(--color-accent-soft);
  color: var(--color-accent);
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

/* 吸底保存栏 */
.savebar {
  position: sticky;
  bottom: 0.85rem;
  z-index: var(--z-nav, 40);
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: flex-end;
  gap: 0.65rem;
  margin-top: 1.35rem;
  padding: 0.72rem 1rem;
  border: 1px solid var(--color-accent-border);
  border-radius: var(--radius-md);
  background: var(--color-surface-elevated);
  box-shadow: 0 10px 30px rgba(0, 0, 0, 0.42);
  backdrop-filter: blur(12px);
}

.savebar__dot {
  width: 0.5rem;
  height: 0.5rem;
  border-radius: 50%;
  background: var(--color-warn);
}

.savebar__count {
  margin-right: auto;
  font-size: var(--text-xs);
  color: var(--color-text-secondary);
}

@media (max-width: 65rem) {
  .settings-tabs {
    flex-wrap: wrap;
    width: 100%;
    border-radius: var(--radius-md);
  }
  .settings-tab {
    padding: 0.42rem 0.8rem;
  }
}
</style>
