<script setup lang="ts">
/**
 * 后台各页共用的导航——**固定左侧栏**。
 *
 * ## 为什么从「顶部胶囊」改成「左侧栏」
 *
 * 1. 9 个入口挤在一条横向胶囊里，`flex-wrap` 一换行就把「一条导航」拆成
 *    「两行按钮」，而它又是 sticky 的，换行后高度变化会让内容跳动；
 * 2. 后台是**高频操作型**界面，导航应当常驻且位置固定，让肌肉记忆生效。
 *    顶部横条在长表格页滚到深处时虽然 sticky，但横向扫视成本高于纵向；
 * 3. 左侧栏可以分组（概览 / 内容 / 教学 / 个人 / 系统）。9 个平铺入口没有
 *    任何结构提示，找「安全」和找「笔记」的认知成本是一样的。
 *
 * 实现上用 `position: fixed` 而不是在 ContentPage 里做两栏 grid：
 * 各视图自己渲染 `<AdminNav />`（15 个视图），改成 fixed 后它们**不需要改动**，
 * 内容区只需用 `--admin-nav-w` 让出左侧宽度（见 ContentPage.vue）。
 */
import { areaPath, homeUrl } from '../utils/nav'

const groups = [
  { title: '概览', links: [{ path: '/dashboard', label: '仪表盘' }] },
  {
    title: '内容',
    links: [
      { path: '/posts', label: '文章' },
      { path: '/taxonomy', label: '标签分类' },
      { path: '/shares', label: '动态' },
    ],
  },
  { title: '教学', links: [{ path: '/exams', label: '考试' }] },
  {
    title: '个人',
    links: [
      { path: '/todos', label: '待办' },
      { path: '/notes', label: '笔记' },
    ],
  },
  {
    title: '系统',
    links: [
      { path: '/settings', label: '站点' },
      { path: '/security', label: '安全' },
    ],
  },
]
</script>

<template>
  <nav class="admin-nav">
    <div class="admin-nav__brand">
      <span class="admin-nav__mark" aria-hidden="true" />
      <span>后台</span>
    </div>

    <div v-for="group in groups" :key="group.title" class="admin-nav__group">
      <p class="admin-nav__group-title">{{ group.title }}</p>
      <RouterLink
        v-for="link in group.links"
        :key="link.path"
        class="admin-nav__link"
        :to="areaPath('admin', link.path)"
      >
        {{ link.label }}
      </RouterLink>
    </div>

    <a class="admin-nav__back" :href="homeUrl('/')">← 返回前台</a>
  </nav>
</template>

<style scoped>
.admin-nav {
  position: fixed;
  top: 0;
  bottom: 0;
  left: 0;
  z-index: 40;
  display: flex;
  flex-direction: column;
  gap: 0.1rem;
  width: var(--admin-nav-w);
  padding: 1.15rem 0.7rem 1rem;
  overflow-y: auto;
  border-right: 1px solid var(--color-border-soft);
  /* 侧栏是**固定悬浮层**，用玻璃底——它能透出背景的氛围，
     又因为是 fixed 不会与内容互相干扰。这是全站保留玻璃的两处之一
     （另一处是顶栏滚动后的状态与弹层）。 */
  background: rgba(12, 10, 20, 0.88);
  backdrop-filter: blur(18px) saturate(1.3);
  -webkit-backdrop-filter: blur(18px) saturate(1.3);
}

.admin-nav__brand {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  padding: 0.25rem 0.7rem 0.9rem;
  border-bottom: 1px solid var(--color-border-soft);
  margin-bottom: 0.5rem;
  font-size: var(--text-base);
  font-weight: 600;
  letter-spacing: 0.02em;
}

.admin-nav__mark {
  width: 0.7rem;
  height: 0.7rem;
  border-radius: 0.2rem;
  background: var(--gradient-accent);
}

.admin-nav__group-title {
  margin: 0.85rem 0 0.3rem;
  padding: 0 0.7rem;
  font-size: 0.6875rem;
  font-weight: 500;
  letter-spacing: 0.1em;
  color: var(--color-text-dim);
}

.admin-nav__link {
  display: block;
  padding: 0.45rem 0.7rem;
  border-radius: var(--radius-sm);
  font-size: var(--text-sm);
  color: var(--color-text-muted);
  transition:
    color 0.16s ease,
    background 0.16s ease;
}

.admin-nav__link:hover {
  color: var(--color-text);
  background: rgba(255, 255, 255, 0.04);
}

/* 当前项：左侧 2px 主色竖条 + 极淡底。
   不用整块主色底——9 个入口里出现一块高饱和底色，会把侧栏变成色块墙。 */
.admin-nav__link.router-link-active {
  color: var(--color-text);
  background: rgba(255, 255, 255, 0.06);
  box-shadow: inset 2px 0 0 var(--color-accent);
}

.admin-nav__back {
  margin-top: auto;
  padding: 0.9rem 0.7rem 0.25rem;
  border-top: 1px solid var(--color-border-soft);
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}

.admin-nav__back:hover {
  color: var(--color-text-muted);
}

/* 窄屏：侧栏改为顶部横向滚动条。
   固定左侧栏在手机上会吃掉 216px，正文只剩不到 150px，完全不可用。 */
@media (max-width: 48rem) {
  .admin-nav {
    position: sticky;
    top: 0;
    bottom: auto;
    flex-direction: row;
    flex-wrap: nowrap;
    align-items: center;
    width: 100%;
    margin-bottom: 1rem;
    padding: 0.5rem 0.6rem;
    overflow-x: auto;
    overflow-y: hidden;
    border-right: none;
    border-bottom: 1px solid var(--color-border-soft);
    scrollbar-width: none;
  }

  .admin-nav::-webkit-scrollbar {
    display: none;
  }

  .admin-nav__brand,
  .admin-nav__group-title,
  .admin-nav__back {
    display: none;
  }

  .admin-nav__group {
    display: contents;
  }

  .admin-nav__link {
    white-space: nowrap;
    padding: 0.4rem 0.65rem;
  }

  .admin-nav__link.router-link-active {
    box-shadow: inset 0 -2px 0 var(--color-accent);
  }
}
</style>
