<script setup lang="ts">
/**
 * 内容页外壳：悬浮玻璃导航 + 内容区 + 页脚。
 *
 * 导航本体是 `SiteHeader.vue`（五项固定菜单），因为首页 / 关于页是整屏布局、
 * 不套这层外壳却要显示同一条导航，两处共用同一组件才不会出现两套菜单。
 *
 * **后台（area=admin）不渲染前台导航**：后台已有自己的 `AdminNav`，两条导航并存
 * 既冗余又抢焦点。故 admin 区域只显示 AdminNav，它自己就是页面顶部的 sticky 元素。
 *
 * ⚠️ 不要在这里持有 SiteHeader 的模板 ref 去测高度：Vue 3 里**组件上的模板 ref
 * 拿到的是组件实例，不是 DOM 元素**——`实例.offsetHeight` 是 `undefined`，
 * `new ResizeObserver().observe(实例)` 抛 `parameter 1 is not of type 'Element'`。
 * 需要子组件 DOM 时让子组件自己测量，或由子组件 `defineExpose` 根元素。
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
    <!-- 后台只显示 AdminNav，不叠前台导航 -->
    <SiteHeader v-if="props.area !== 'admin'" :area="props.area" />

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
