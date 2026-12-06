<script setup lang="ts">
/**
 * 内容页外壳：导航 + **画布** + 页脚。
 *
 * 导航本体是 `SiteHeader.vue`（五项固定菜单），因为首页 / 关于页是整屏布局、
 * 不套这层外壳却要显示同一条导航，两处共用同一组件才不会出现两套菜单。
 *
 * ## 画布（2026-11 改版的核心）
 *
 * 改版前内容直接铺在彩色渐变背景上，卡片又是半透明，于是每张卡片透出的
 * 背景色都不同（同一组统计卡从左到右由粉变蓝），整体观感「脏」且不稳定。
 *
 * 现在 `.shell__main` 是一块近不透明的实体面板（`--color-canvas`），
 * 带细边框与大圆角，内容坐在它上面。背景只在面板之外——页边、导航背后、
 * 页脚下方——露出，从「画面主角」退为「氛围」。
 *
 * 这同时解决三件事：卡片底色稳定、文字对比度不再取决于背景图亮度、
 * 页面有了明确的边界感（此前内容与背景没有分界，看起来像半成品）。
 *
 * ## 后台
 *
 * `area=admin` 时不渲染前台导航，也不套画布——后台是工具型界面，
 * 信息密度高，画布会白白吃掉左右各 2rem。`AdminNav` 自己是一根
 * **固定左侧栏**（`position: fixed`），因此内容区只需让出左侧宽度，
 * 各视图里原有的 `<AdminNav />` 调用不需要改动。
 *
 * ⚠️ 不要在这里持有 SiteHeader 的模板 ref 去测高度：Vue 3 里**组件上的模板 ref
 * 拿到的是组件实例，不是 DOM 元素**——`实例.offsetHeight` 是 `undefined`，
 * `new ResizeObserver().observe(实例)` 抛 `parameter 1 is not of type 'Element'`。
 * 需要子组件 DOM 时让子组件自己测量，或由子组件 `defineExpose` 根元素。
 */
import { computed } from 'vue'

import BackToTop from './BackToTop.vue'
import SiteFooter from './SiteFooter.vue'
import SiteHeader from './SiteHeader.vue'
import QuickNoteDialog from './QuickNoteDialog.vue'
import { useSiteStore } from '../stores/site'
type Area = 'blog' | 'share' | 'admin'

const props = withDefaults(defineProps<{ area?: Area }>(), { area: 'blog' })

const site = useSiteStore()
const isAdmin = computed(() => props.area === 'admin')
</script>

<template>
  <div class="shell" :class="{ 'shell--admin': isAdmin }">
    <!-- 后台只显示 AdminNav（各视图自己渲染），不叠前台导航 -->
    <SiteHeader v-if="!isAdmin" :area="props.area" />

    <main class="shell__main">
      <slot />
    </main>

    <!-- 后台任意页面都可用 Ctrl/⌘ + K 唤起快速笔记（规划书 10.2） -->
    <QuickNoteDialog v-if="isAdmin" />

    <!-- 后台不显示前台页脚：页脚属于「对外站点」的收尾，放在工具型界面里
         既没有信息价值，又会在左侧栏让位后偏到内容区中间，看着像错位。 -->
    <SiteFooter v-if="!isAdmin" :config="site.config" />
    <BackToTop v-if="!isAdmin" />
  </div>
</template>

<style scoped>
.shell {
  display: flex;
  flex-direction: column;
  min-height: 100vh;
}

.shell__main {
  width: min(var(--content-max), calc(100% - 2rem));
  margin: var(--space-5) auto var(--space-10);
  padding: var(--space-8) var(--space-8) var(--space-10);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-xl);
  background: var(--color-canvas);
  box-shadow: var(--shadow-canvas);
}

.shell > :deep(.footer) {
  margin-top: auto;
}

/* 后台：让出左侧固定导航的宽度，内容区**也**坐在画布上。 */
.shell--admin {
  padding-left: calc(var(--admin-nav-w) + var(--space-6));
  padding-right: var(--space-6);
}

.shell--admin .shell__main {
  flex: 1;
  width: 100%;
  max-width: var(--content-admin-max);
  margin: var(--space-5) auto var(--space-8);
  padding: var(--space-6) var(--space-8) var(--space-8);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-xl);
  background: var(--color-canvas-admin);
  box-shadow: var(--shadow-canvas);
}

/* 窄屏：画布去掉左右外边距，把宽度全部让给内容。
   卡片本身已有内边距，再套一层画布内边距会让正文窄到 20 个汉字以内。 */
@media (max-width: 48rem) {
  .shell__main {
    width: calc(100% - 1rem);
    padding: 1.25rem 1rem 2rem;
  }

  /*
   * 窄屏下后台**改成通栏**：
   *
   * 后台导航是 sticky 的横向条，它渲染在 <main> 里面。只要 main 有外边距、
   * 边框与圆角，这根条就会左右各缩进 1.5rem，滚动时内容从两侧的缝里漏出来，
   * 看着像「页面漏了」。手机上那张卡片的观感远不如一条齐边导航重要。
   *
   * 导航自己再用负外边距抵消 main 的 1rem 横向内边距（见 AdminNav.vue），
   * 最终条带与视口同宽。
   */
  .shell--admin {
    padding-left: 0;
    padding-right: 0;
  }

  .shell--admin .shell__main {
    margin: 0;
    padding: 1rem 1rem 1.5rem;
    border: 0;
    border-radius: 0;
  }
}
</style>
