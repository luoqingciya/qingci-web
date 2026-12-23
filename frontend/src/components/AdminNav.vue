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
import { onMounted, ref } from 'vue'
import { areaPath, homeUrl } from '../utils/nav'

const nav = ref<HTMLElement | null>(null)
onMounted(() => {
  const bar = nav.value
  const active = bar?.querySelector<HTMLElement>('.router-link-active')
  if (bar && active && bar.scrollWidth > bar.clientWidth) {
    bar.scrollLeft = active.offsetLeft - (bar.clientWidth - active.offsetWidth) / 2
  }
})

/** 派发事件唤起快速笔记弹层（它挂在 ContentPage 里，见 QuickNoteDialog） */
function openQuickNote(): void {
  window.dispatchEvent(new CustomEvent('qingci:quick-note'))
}

const groups = [
  { title: '概览', links: [{ path: '/dashboard', label: '仪表盘' }] },
  {
    title: '门户与内容',
    links: [
      { path: '/portal', label: '导航门户' },
      { path: '/posts', label: '文章' },
      { path: '/taxonomy', label: '标签分类' },
      { path: '/shares', label: '动态' },
      { path: '/exams', label: '考试' },
    ],
  },
  {
    title: '个人工具',
    links: [
      { path: '/todos', label: '待办' },
      { path: '/notes', label: '笔记' },
      { path: '/tools', label: '工具箱' },
    ],
  },
  {
    title: '服务托管',
    links: [
      { path: '/sites', label: '静态站点' },
      { path: '/certs', label: '证书与反代' },
    ],
  },
  {
    title: '基础设施',
    links: [
      { path: '/server', label: '服务器' },
      { path: '/ops', label: '运维' },
      { path: '/shell', label: '终端' },
      { path: '/backup', label: '备份' },
      { path: '/settings', label: '站点' },
      { path: '/security', label: '安全' },
    ],
  },
]
</script>

<template>
  <nav ref="nav" class="admin-nav" aria-label="后台导航">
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

    <!-- 触屏设备按不出 Ctrl+K：给一个能点的入口（窄屏才显示） -->
    <button class="admin-nav__quick" type="button" @click="openQuickNote">
      <span aria-hidden="true">＋</span> 随手记
    </button>

    <a class="admin-nav__back" :href="homeUrl('/')">← 返回前台</a>
  </nav>
</template>

<style scoped>
.admin-nav {
  position: fixed;
  top: 0;
  bottom: 0;
  left: 0;
  z-index: var(--z-nav, 30);
  display: flex;
  flex-direction: column;
  gap: 0.1rem;
  width: var(--admin-nav-w);
  padding: 1.15rem 0.7rem 1rem;
  overflow-y: auto;
  overscroll-behavior: contain;
  border-right: 1px solid var(--color-border-soft);
  background: var(--color-glass-nav-strong);
  box-shadow: var(--shadow-popover);
  backdrop-filter: blur(var(--glass-blur, 16px)) saturate(1.3);
  -webkit-backdrop-filter: blur(var(--glass-blur, 16px)) saturate(1.3);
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
  width: 0.75rem;
  height: 0.75rem;
  border-radius: var(--radius-xs);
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
  background: var(--color-hover);
}

.admin-nav__link.router-link-active {
  color: var(--color-text);
  background: var(--color-accent-soft);
  box-shadow: inset 2px 0 0 var(--color-accent);
}

/* 「随手记」只在窄屏出现：桌面端 Ctrl/⌘+K 更快，多一个按钮只是噪音 */
.admin-nav__quick {
  display: none;
  flex: 0 0 auto;
  padding: 0.4rem 0.65rem;
  border: 1px solid var(--color-accent-border);
  border-radius: var(--radius-pill);
  background: transparent;
  color: var(--color-text);
  font-size: var(--text-sm);
  white-space: nowrap;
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
    z-index: var(--z-nav, 30);
    flex-direction: row;
    flex-wrap: nowrap;
    align-items: center;
    width: auto;
    /* 抵消 ContentPage 里 <main> 的 1rem 横向内边距，让条带与视口同宽
       （窄屏下后台已改成通栏，见 ContentPage.vue 的注释） */
    margin-inline: -1rem;
    margin-bottom: 1rem;
    padding: 0.5rem 1rem;
    overflow-x: auto;
    overflow-y: hidden;
    border-right: none;
    border-bottom: 1px solid var(--color-border-soft);
    scrollbar-width: thin;
  }

  .admin-nav::-webkit-scrollbar {
    height: 3px;
  }

  .admin-nav__brand,
  .admin-nav__group-title {
    display: none;
  }

  /* 「返回前台」必须留着：手机端后台没有别的出口，隐藏它等于把人关在后台。
     收成一个不换行的窄按钮，跟在横条末尾（横条本身可横向滚动）。 */
  .admin-nav__quick {
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
    margin-left: auto;
  }

  .admin-nav__back {
    flex: 0 0 auto;
    /* 覆写侧栏版的「沉到底部」：横条里它只是一个靠右的小按钮 */
    margin-top: 0;
    margin-left: 0.4rem;
    border-top: none;
    padding: 0.4rem 0.6rem;
    white-space: nowrap;
    font-size: var(--text-sm);
    border: 1px solid var(--color-border-soft);
    border-radius: var(--radius-pill);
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
