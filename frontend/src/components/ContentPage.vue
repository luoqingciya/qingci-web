<script setup lang="ts">
/**
 * 内容页外壳：悬浮玻璃导航 + 内容区 + 页脚。
 *
 * 导航本体已抽到 `SiteHeader.vue`——因为首页 / 关于页是整屏布局、不套这层外壳，
 * 却需要显示同一条导航（全站统一五项菜单），两处共用同一组件才不会出现两套菜单。
 *
 * 本组件只负责：外壳布局、页脚与快速笔记。
 *
 * ⚠️ **不要在这里持有 SiteHeader 的模板 ref 去测高度**：Vue 3 里组件上的模板 ref
 * 拿到的是**组件实例**而非 DOM 元素，`new ResizeObserver().observe(实例)` 会抛
 * `parameter 1 is not of type 'Element'`，而 `实例.offsetHeight` 是 `undefined`
 * （曾把 `--shell-header-h` 写成 "undefinedpx"，导致后台二级导航 sticky 偏移失效）。
 * 高度上报已移入 SiteHeader 自身，它写 `:root` 上的 `--shell-header-h`，
 * AdminNav 作为后代照样继承得到。
 */
import SiteFooter from './SiteFooter.vue'
import SiteHeader from './SiteHeader.vue'
import QuickNoteDialog from './QuickNoteDialog.vue'
import { useSiteStore } from '../stores/site'
type Area = 'blog' | 'share' | 'admin'

const props = withDefaults(defineProps<{ area?: Area }>(), { area: 'blog' })

const site = useSiteStore()
</script>

<template>
  <div class="shell">
    <SiteHeader :area="props.area" />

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
