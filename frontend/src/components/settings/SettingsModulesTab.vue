<script setup lang="ts">
import type { PlatformModules } from '../../api/platform'

defineProps<{
  modules: PlatformModules
}>()

type ModuleBoolKey =
  | 'enable_portal'
  | 'enable_blog'
  | 'enable_share'
  | 'enable_exam'
  | 'enable_tools'
  | 'enable_sites'

const emit = defineEmits<{
  toggleModule: [key: ModuleBoolKey, value: boolean]
}>()

const ITEMS: { key: ModuleBoolKey; title: string; desc: string; routeHint: string }[] = [
  {
    key: 'enable_portal',
    title: '服务导航',
    desc: '个人服务 Launchpad 卡片门户，支持公开/私有分级与状态灯。',
    routeHint: '/portal',
  },
  {
    key: 'enable_blog',
    title: '博客文章',
    desc: '文章列表、分类标签、归档与全站全文搜索入口。',
    routeHint: '/blog',
  },
  {
    key: 'enable_share',
    title: '生活动态',
    desc: '轻量图文碎片与心情时间线展示。',
    routeHint: '/share',
  },
  {
    key: 'enable_exam',
    title: '在线考试',
    desc: '题库刷题、错题本、正式监考与统计导出能力。',
    routeHint: '/exam',
  },
  {
    key: 'enable_tools',
    title: '个人工具箱',
    desc: '三阶魔方复原、短链接、加密剪贴板、文件中转与 HTTP 定时任务。',
    routeHint: '/cube · /go · /p · /d',
  },
  {
    key: 'enable_sites',
    title: '静态网站托管',
    desc: '上传压缩包发布独立站点或子路径静态产物。',
    routeHint: '/s/<slug>/',
  },
]

function onToggle(key: ModuleBoolKey, event: Event): void {
  const checked = (event.target as HTMLInputElement).checked
  emit('toggleModule', key, checked)
}
</script>

<template>
  <section class="st-card">
    <div class="st-card__head">
      <div class="st-card__head-info">
        <h2 class="st-card__title">平台功能模块开关</h2>
        <p class="st-card__desc">
          按需启停各板块，关闭后前台导航栏将自动隐藏对应入口（由 Rust 网关持久化至 <code>ops_kv_state</code>）。修改后点击全局「保存」生效。
        </p>
      </div>
    </div>

    <div class="st-grid-3">
      <div
        v-for="item in ITEMS"
        :key="item.key"
        class="mod-card"
        :class="{ 'is-enabled': modules[item.key] }"
      >
        <div class="mod-card__top">
          <div>
            <h3 class="mod-card__title">{{ item.title }}</h3>
            <code class="mod-card__route">{{ item.routeHint }}</code>
          </div>
          <label class="st-switch">
            <input
              :checked="modules[item.key]"
              class="st-switch__input"
              type="checkbox"
              :aria-label="`启用${item.title}`"
              @change="onToggle(item.key, $event)"
            />
            <span class="st-switch__track"><span class="st-switch__thumb" /></span>
          </label>
        </div>
        <p class="mod-card__desc">{{ item.desc }}</p>
        <span class="mod-card__state" :class="modules[item.key] ? 'is-on' : 'is-off'">
          {{ modules[item.key] ? '已启用' : '已停用' }}
        </span>
      </div>
    </div>
  </section>
</template>

<style scoped src="./settings-shared.css"></style>
<style scoped>
.mod-card {
  display: flex;
  flex-direction: column;
  gap: 0.65rem;
  padding: 1rem 1.05rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-md);
  background: var(--color-input);
  transition: border-color 0.2s ease, background-color 0.2s ease;
}

.mod-card.is-enabled {
  border-color: var(--color-accent-border);
  background: linear-gradient(160deg, var(--color-accent-soft), var(--color-input) 55%);
}

.mod-card__top {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 0.75rem;
}

.mod-card__title {
  margin: 0;
  font-size: 0.95rem;
  font-weight: 600;
  color: var(--color-text);
}

.mod-card__route {
  display: inline-block;
  margin-top: 0.2rem;
  font-size: 0.7rem;
  color: var(--color-text-dim);
}

.mod-card__desc {
  margin: 0;
  flex: 1;
  font-size: 0.78rem;
  line-height: 1.5;
  color: var(--color-text-muted);
}

.mod-card__state {
  align-self: flex-start;
  padding: 0.14rem 0.5rem;
  border-radius: var(--radius-pill);
  font-size: 0.68rem;
  font-weight: 500;
}

.mod-card__state.is-on {
  background: var(--color-ok-bg);
  color: var(--color-ok);
}

.mod-card__state.is-off {
  background: var(--color-surface-soft);
  color: var(--color-text-dim);
}
</style>
