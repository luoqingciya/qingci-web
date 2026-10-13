<script setup lang="ts">
/**
 * 内容页外壳：悬浮玻璃导航 + 内容区 + 页脚。
 *
 * 导航本体已抽到 `SiteHeader.vue`——因为首页 / 关于页是整屏布局、不套这层外壳，
 * 却需要显示同一条导航（全站统一五项菜单），两处共用同一组件才不会出现两套菜单。
 *
 * 本组件只负责：外壳布局、二级导航（AdminNav）的粘性偏移量、页脚与快速笔记。
 *
 * 导航是**悬浮**的：`position: sticky` + 四周留白 + 大圆角 + 背景模糊，
 * 视觉上与内容脱开；滚动后略微加深，避免内容从它下面穿过时看着糊在一起。
 */
import { onMounted, onUnmounted, ref } from 'vue'

import SiteFooter from './SiteFooter.vue'
import SiteHeader from './SiteHeader.vue'
import QuickNoteDialog from './QuickNoteDialog.vue'
import { useSiteStore } from '../stores/site'
type Area = 'blog' | 'share' | 'admin'

const props = withDefaults(defineProps<{ area?: Area }>(), { area: 'blog' })

const site = useSiteStore()

/**
 * 头部实测高度写进 `--shell-header-h`。
 *
 * 后台页面在同一个外壳里还有二级导航（AdminNav），它也要悬浮。两个 sticky
 * 元素若用同一个 `top`，滚动时必然重叠——二级导航必须落在头部**下方**。
 * 头部高度随宽度换行而变（窄屏导航会折成两行），所以硬编码一个数字迟早会错，
 * 这里用 ResizeObserver 实测。
 */
const shellEl = ref<HTMLElement | null>(null)
const headerEl = ref<HTMLElement | null>(null)
let headerObserver: ResizeObserver | null = null

function syncHeaderHeight(): void {
  if (!shellEl.value || !headerEl.value) return
  shellEl.value.style.setProperty('--shell-header-h', `${headerEl.value.offsetHeight}px`)
}

onMounted(() => {
  syncHeaderHeight()
  if (headerEl.value && typeof ResizeObserver !== 'undefined') {
    headerObserver = new ResizeObserver(syncHeaderHeight)
    headerObserver.observe(headerEl.value)
  }
})

onUnmounted(() => {
  headerObserver?.disconnect()
  headerObserver = null
})
</script>

<template>
  <div ref="shellEl" class="shell">
    <SiteHeader ref="headerEl" :area="props.area" />

    <main class="shell__main">
      <slot />
    </main>

    <!-- 后台任意页面都可用 Ctrl/⌘ + K 唤起快速笔记（规划书 10.2） -->
    <QuickNoteDialog v-if="props.area === 'admin'" />

    <SiteFooter :config="site.config" />
  </div>
</template>

<style scoped>
.shell {
  display: flex;
  flex-direction: column;
  min-height: 100vh;
}

.shell__main {
  flex: 1;
  width: 100%;
  max-width: var(--content-max);
  margin: 0 auto;
  padding: 0 1.5rem 3rem;
}
</style>
