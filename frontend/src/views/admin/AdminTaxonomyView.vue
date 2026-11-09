<script setup lang="ts">
/**
 * 标签与分类管理。
 *
 * 这一页补的是一个**缺口**：此前分类和标签只有「列表」与「新建」，没有改名、
 * 没有删除——任何建错的东西（打错字、重复、不想要了）永久留在库里，只能改数据库。
 * 而「重名」正是这个缺口最容易撞到的表现：唯一约束只在 slug 上，同名可以反复
 * 创建成功（中文名 slug 随机兜底、英文名自动加后缀，都不报错），结果勾选列表里
 * 出现两个同名项，用户不知道该勾哪个。
 *
 * 两个设计取舍：
 *
 * 1. **改名不动 slug**。slug 在链接里，跟着名字变会让已发出的链接全部 404。
 *    想改 slug 得显式操作（本页暂不提供，需要时再开）。
 * 2. **删除先看影响面**。行上直接显示「被几篇文章使用」，确认弹窗里再写一遍——
 *    删掉分类会让文章变「未分类」，删掉标签会让文章失去该标签。
 */
import { onMounted, ref } from 'vue'

import {
  createCategory,
  createTag,
  deleteCategory,
  deleteTag,
  fetchAdminCategories,
  fetchAdminTags,
  mergeTag,
  updateCategory,
  updateTag,
} from '../../api/blog'
import type { TaxonomyRow } from '../../api/types'
import AdminNav from '../../components/AdminNav.vue'
import ContentPage from '../../components/ContentPage.vue'
import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
import { useToast } from '../../composables/useToast'

const dialog = useDialog()
const toast = useToast()

const categories = ref<TaxonomyRow[]>([])
const tags = ref<TaxonomyRow[]>([])
const loading = ref(true)
const busy = ref(false)
const error = ref<string | null>(null)

function showError(message: string): void {
  error.value = message
}

function fail(err: unknown, fallback: string): void {
  showError(err instanceof Error ? err.message : fallback)
}

/** 按名称找（忽略大小写，与后端的查重口径一致）。 */
function findByName(rows: TaxonomyRow[], name: string): TaxonomyRow | undefined {
  const lower = name.trim().toLowerCase()
  return rows.find((row) => row.name.toLowerCase() === lower)
}

async function load(): Promise<void> {
  loading.value = true
  error.value = null
  try {
    const [categoryRows, tagRows] = await Promise.all([fetchAdminCategories(), fetchAdminTags()])
    categories.value = categoryRows
    tags.value = tagRows
  } catch (err) {
    fail(err, '加载失败')
  } finally {
    loading.value = false
  }
}

/** 名称输入框（新建与改名共用）。取消或空串返回 null。 */
async function askName(title: string, value = ''): Promise<string | null> {
  const name = await dialog.promptOne({
    title,
    label: '名称',
    placeholder: '例如：前端笔记',
    confirmText: '确定',
    value,
  })
  const trimmed = name?.trim()
  return trimmed ? trimmed : null
}

/** 名称已存在时的统一提示（前端先判一次，后端的幂等作为兜底）。 */
function warnDuplicate(rows: TaxonomyRow[], name: string): boolean {
  const existing = findByName(rows, name)
  if (!existing) return false
  showError(`已存在同名项「${existing.name}」——直接使用它即可，不必重复创建`)
  return true
}

// ---------------- 分类 ----------------

async function addCategory(): Promise<void> {
  const name = await askName('新建分类')
  if (!name || warnDuplicate(categories.value, name)) return

  busy.value = true
  try {
    const created = await createCategory({ name })
    toast.success(`分类「${created.name}」已就绪`)
    await load()
  } catch (err) {
    fail(err, '创建分类失败')
  } finally {
    busy.value = false
  }
}

async function renameCategory(item: TaxonomyRow): Promise<void> {
  const name = await askName('分类改名', item.name)
  if (!name || name === item.name) return
  const clash = findByName(categories.value, name)
  if (clash && clash.id !== item.id) {
    showError(`已存在同名分类「${clash.name}」`)
    return
  }

  busy.value = true
  try {
    await updateCategory(item.id, { name })
    toast.success(`分类已改名为「${name}」`)
    await load()
  } catch (err) {
    fail(err, '改名失败')
  } finally {
    busy.value = false
  }
}

async function removeCategory(item: TaxonomyRow): Promise<void> {
  const confirmed = await dialog.confirm({
    title: `删除分类「${item.name}」？`,
    message: item.post_count
      ? `该分类下有 ${item.post_count} 篇文章，删除后它们会变成「未分类」。`
      : '该分类下没有文章。',
    confirmText: '删除',
    tone: 'danger',
  })
  if (!confirmed) return

  busy.value = true
  try {
    // 影响面已经在上面展示给用户了，所以直接带 force，不必再让后端拒一次
    await deleteCategory(item.id, item.post_count > 0)
    toast.success(`已删除分类「${item.name}」`)
    await load()
  } catch (err) {
    fail(err, '删除失败')
  } finally {
    busy.value = false
  }
}

// ---------------- 标签 ----------------

async function addTag(): Promise<void> {
  const name = await askName('新建标签')
  if (!name || warnDuplicate(tags.value, name)) return

  busy.value = true
  try {
    const created = await createTag({ name })
    toast.success(`标签「${created.name}」已就绪`)
    await load()
  } catch (err) {
    fail(err, '创建标签失败')
  } finally {
    busy.value = false
  }
}

async function renameTag(item: TaxonomyRow): Promise<void> {
  const name = await askName('标签改名', item.name)
  if (!name || name === item.name) return
  const clash = findByName(tags.value, name)
  if (clash && clash.id !== item.id) {
    showError(`已存在同名标签「${clash.name}」——想合并请用「合并」`)
    return
  }

  busy.value = true
  try {
    await updateTag(item.id, { name })
    toast.success(`标签已改名为「${name}」`)
    await load()
  } catch (err) {
    fail(err, '改名失败')
  } finally {
    busy.value = false
  }
}

async function removeTag(item: TaxonomyRow): Promise<void> {
  const confirmed = await dialog.confirm({
    title: `删除标签「${item.name}」？`,
    message: item.post_count
      ? `该标签还被 ${item.post_count} 篇文章使用，删除后这些文章会失去此标签。`
      : '该标签没有被任何文章使用。',
    confirmText: '删除',
    tone: 'danger',
  })
  if (!confirmed) return

  busy.value = true
  try {
    await deleteTag(item.id, item.post_count > 0)
    toast.success(`已删除标签「${item.name}」`)
    await load()
  } catch (err) {
    fail(err, '删除失败')
  } finally {
    busy.value = false
  }
}

/**
 * 合并：把本标签的文章挂到另一个标签上，然后删掉本标签。
 *
 * 目标用「输入名称」而不是下拉选择——对话框组件只有文本输入（没有 select），
 * 而本页已经加载了完整标签列表，输入后在前端匹配 id 即可，不必为此改组件。
 */
async function mergeTagInto(item: TaxonomyRow): Promise<void> {
  const others = tags.value.filter((tag) => tag.id !== item.id)
  if (!others.length) {
    showError('至少要有两个标签才能合并')
    return
  }

  const input = await dialog.promptOne({
    title: `把「${item.name}」并入哪个标签？`,
    label: '目标标签名称',
    placeholder: others
      .slice(0, 3)
      .map((tag) => tag.name)
      .join(' / '),
    confirmText: '下一步',
  })
  const name = input?.trim()
  if (!name) return

  const target = findByName(others, name)
  if (!target) {
    showError(`没有找到名为「${name}」的标签`)
    return
  }

  const confirmed = await dialog.confirm({
    title: '确认合并？',
    message:
      `「${item.name}」下的 ${item.post_count} 篇文章会改挂到「${target.name}」，` +
      `随后「${item.name}」被删除。此操作不可撤销。`,
    confirmText: '合并',
    tone: 'warn',
  })
  if (!confirmed) return

  busy.value = true
  try {
    await mergeTag(item.id, target.id)
    toast.success(`已把「${item.name}」并入「${target.name}」`)
    await load()
  } catch (err) {
    fail(err, '合并失败')
  } finally {
    busy.value = false
  }
}

onMounted(() => {
  setPageMeta({ title: '标签与分类' })
  void load()
})
</script>

<template>
  <ContentPage area="admin">
    <AdminNav />

    <div class="head">
      <h1 class="title">标签与分类</h1>
    </div>

    <p class="hint">
      新建同名项会直接复用已有的那个（不会重复创建）。改名不改动链接里的 slug。
      删除前会先告诉你影响几篇文章。标签可以合并——用来收拾重复或语义相近的标签。
    </p>

    <p v-if="error" class="hint hint--error">{{ error }}</p>

    <section class="block">
      <div class="block__head">
        <h2 class="block__title">分类（{{ categories.length }}）</h2>
        <button class="button" type="button" :disabled="busy" @click="addCategory">
          新建分类
        </button>
      </div>

      <p v-if="loading" class="hint">加载中…</p>
      <p v-else-if="!categories.length" class="hint">还没有分类。</p>
      <ul v-else class="list">
        <li v-for="item in categories" :key="item.id" class="item">
          <div class="item__main">
            <span class="item__name">{{ item.name }}</span>
            <code class="item__slug">{{ item.slug }}</code>
          </div>
          <span class="item__count" :class="{ 'item__count--zero': !item.post_count }">
            {{ item.post_count }} 篇
          </span>
          <div class="item__ops">
            <button class="link" type="button" :disabled="busy" @click="renameCategory(item)">
              改名
            </button>
            <button
              class="link link--danger"
              type="button"
              :disabled="busy"
              @click="removeCategory(item)"
            >
              删除
            </button>
          </div>
        </li>
      </ul>
    </section>

    <section class="block">
      <div class="block__head">
        <h2 class="block__title">标签（{{ tags.length }}）</h2>
        <button class="button" type="button" :disabled="busy" @click="addTag">新建标签</button>
      </div>

      <p v-if="loading" class="hint">加载中…</p>
      <p v-else-if="!tags.length" class="hint">还没有标签。</p>
      <ul v-else class="list">
        <li v-for="item in tags" :key="item.id" class="item">
          <div class="item__main">
            <span class="item__name">{{ item.name }}</span>
            <code class="item__slug">{{ item.slug }}</code>
          </div>
          <span class="item__count" :class="{ 'item__count--zero': !item.post_count }">
            {{ item.post_count }} 篇
          </span>
          <div class="item__ops">
            <button class="link" type="button" :disabled="busy" @click="renameTag(item)">
              改名
            </button>
            <button
              class="link"
              type="button"
              :disabled="busy || tags.length < 2"
              @click="mergeTagInto(item)"
            >
              合并
            </button>
            <button
              class="link link--danger"
              type="button"
              :disabled="busy"
              @click="removeTag(item)"
            >
              删除
            </button>
          </div>
        </li>
      </ul>
    </section>
  </ContentPage>
</template>

<style scoped>
/* 页面级说明：这是次要信息，不能和列表内容同级。
   改版前它用的是全局 `.hint`，在纯黑底上偏亮，而且没有行宽限制——
   一整段横跨 900px，读起来很累。 */
.hint {
  max-width: 52rem;
  margin: 0 0 1.25rem;
  font-size: var(--text-sm);
  line-height: 1.8;
  color: var(--color-text-dim);
}

/* 必须重新声明：scoped `.hint` 的特异性与全局 `.hint--error` 相同，
   且组件样式后加载，会把错误态的红色盖掉。 */
.hint--error {
  color: var(--color-danger);
}

/* 每个分组一张卡：分类与标签是两个独立的管理对象，
   改版前它们只有间距分隔，滚动时分不清「标签」从哪里开始。 */
.block {
  margin-bottom: 1rem;
  padding: 1.15rem 1.3rem 1.25rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius);
  background: var(--color-surface);
  box-shadow: var(--shadow-card);
}

.block__head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  margin-bottom: 0.35rem;
}

.block__title {
  margin: 0;
  font-size: var(--text-base);
  font-weight: 600;
}

.list {
  margin: 0;
  padding: 0;
  list-style: none;
}

/* 后台列表是分隔行，不是卡片——`.item` 刻意不抽到全局（见项目约定） */
.item {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.75rem;
  padding: 0.6rem 0.5rem;
  border-bottom: 1px solid var(--color-border-soft);
  border-radius: var(--radius-sm);
  transition: background 0.16s ease;
}

.item:last-child {
  border-bottom: none;
}

.item:hover {
  background: rgba(255, 255, 255, 0.025);
}

.item__main {
  display: flex;
  flex: 1;
  min-width: 10rem;
  align-items: baseline;
  gap: 0.55rem;
}

.item__name {
  font-size: var(--text-base);
  font-weight: 500;
}

/* slug 是会被写进链接的机器值，用等宽字 + 凹槽底与中文名区分 */
.item__slug {
  padding: 0.05rem 0.35rem;
  border-radius: 4px;
  background: var(--color-input);
  font-family: var(--font-mono);
  font-size: 0.6875rem;
  color: var(--color-text-dim);
}

.item__count {
  min-width: 3.5rem;
  font-size: var(--text-xs);
  color: var(--color-text-dim);
  text-align: right;
  font-variant-numeric: tabular-nums;
}

/* 没被使用的项淡一些——它们通常是待清理的候选 */
.item__count--zero {
  opacity: 0.55;
}

.item__ops {
  display: flex;
  align-items: center;
  gap: 0.1rem;
}

/* 操作链接加大点击区（全局 `.link` 只有 23px 高） */
.item__ops .link {
  padding: 0.3rem 0.45rem;
  border-radius: var(--radius-sm);
}

.item__ops .link:hover {
  background: rgba(255, 255, 255, 0.05);
}

@media (max-width: 48rem) {
  .block {
    padding: 1rem;
  }

  .item__count {
    min-width: 0;
  }

  .item__ops {
    width: 100%;
    justify-content: flex-end;
  }
}
</style>
