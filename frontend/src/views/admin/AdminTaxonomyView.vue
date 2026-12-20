<script setup lang="ts">
import PageHeader from '../../components/PageHeader.vue'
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
import { computed, nextTick, onMounted, ref } from 'vue'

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
import PageState from '../../components/PageState.vue'
import SelectField from '../../components/SelectField.vue'
import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
import { useToast } from '../../composables/useToast'

const dialog = useDialog()
const toast = useToast()

const categories = ref<TaxonomyRow[]>([])
const tags = ref<TaxonomyRow[]>([])
const loading = ref(true)
const loadError = ref<string | null>(null)
const busy = ref(false)
const filterText = ref('')
const onlyUnused = ref(false)

// 合并标签原生弹窗
const mergeDialogRef = ref<HTMLDialogElement | null>(null)
const mergeSource = ref<TaxonomyRow | null>(null)
const mergeTargetId = ref<number | null>(null)

const filteredCategories = computed(() => filterRows(categories.value))
const filteredTags = computed(() => filterRows(tags.value))
const mergeTargetOptions = computed(() => {
  const sourceId = mergeSource.value?.id
  return tags.value
    .filter((tag) => tag.id !== sourceId)
    .map((tag) => ({ value: tag.id, label: `${tag.name}（${tag.post_count} 篇）` }))
})
const mergeTarget = computed(() => tags.value.find((tag) => tag.id === mergeTargetId.value) ?? null)

function filterRows(rows: TaxonomyRow[]): TaxonomyRow[] {
  const q = filterText.value.trim().toLowerCase()
  return rows.filter((row) => {
    if (onlyUnused.value && row.post_count > 0) return false
    if (!q) return true
    return row.name.toLowerCase().includes(q) || row.slug.toLowerCase().includes(q)
  })
}

function showError(message: string): void {
  toast.error(message)
}

function fail(err: unknown, fallback: string): void {
  showError(err instanceof Error ? err.message : fallback)
}

/** 按名称找（忽略大小写，与后端的查重口径一致）。 */
function findByName(rows: TaxonomyRow[], name: string): TaxonomyRow | undefined {
  const lower = name.trim().toLowerCase()
  return rows.find((row) => row.name.toLowerCase() === lower)
}

async function load(options: { silent?: boolean } = {}): Promise<void> {
  const silent = options.silent ?? false
  if (!silent) loading.value = true
  loadError.value = null
  try {
    const [categoryRows, tagRows] = await Promise.all([fetchAdminCategories(), fetchAdminTags()])
    categories.value = categoryRows
    tags.value = tagRows
  } catch (err) {
    const msg = err instanceof Error ? err.message : '加载失败'
    if (silent || categories.value.length || tags.value.length) {
      toast.error(msg)
    } else {
      loadError.value = msg
    }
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
    await load({ silent: true })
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
    await load({ silent: true })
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
    await load({ silent: true })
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
    await load({ silent: true })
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
    await load({ silent: true })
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
    await load({ silent: true })
  } catch (err) {
    fail(err, '删除失败')
  } finally {
    busy.value = false
  }
}

/**
 * 合并：把本标签的文章挂到另一个标签上，然后删掉本标签。
 * 下拉直接列出所有候选标签及影响篇数，避免手输名称拼写出错。
 */
async function mergeTagInto(item: TaxonomyRow): Promise<void> {
  const others = tags.value.filter((tag) => tag.id !== item.id)
  if (!others.length) {
    showError('至少要有两个标签才能合并')
    return
  }
  mergeSource.value = item
  mergeTargetId.value = others[0]?.id ?? null
  await nextTick()
  const el = mergeDialogRef.value
  if (el && !el.open) el.showModal()
}

function closeMergeDialog(): void {
  if (busy.value) return
  mergeDialogRef.value?.close()
  mergeSource.value = null
  mergeTargetId.value = null
}

function onMergeBackdropClick(event: MouseEvent): void {
  if (event.target === mergeDialogRef.value) closeMergeDialog()
}

async function confirmMerge(): Promise<void> {
  const source = mergeSource.value
  const target = mergeTarget.value
  if (!source || !target || busy.value) return

  busy.value = true
  try {
    await mergeTag(source.id, target.id)
    mergeDialogRef.value?.close()
    mergeSource.value = null
    mergeTargetId.value = null
    toast.success(`已把「${source.name}」并入「${target.name}」`)
    await load({ silent: true })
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

    <PageHeader title="标签与分类" />

    <p class="hint">
      新建同名项会直接复用已有的那个（不会重复创建）。改名不改动链接里的 slug。
      删除前会先告诉你影响几篇文章。标签可以合并——用来收拾重复或语义相近的标签。
    </p>

    <div v-if="!loading && !loadError" class="toolbar">
      <input
        v-model="filterText"
        class="input toolbar__search"
        type="search"
        maxlength="64"
        placeholder="过滤分类或标签名称 / slug…"
        aria-label="过滤分类或标签"
      />
      <button
        class="chip"
        :class="{ 'is-active': onlyUnused }"
        type="button"
        @click="onlyUnused = !onlyUnused"
      >
        仅看未使用（0 篇）
      </button>
    </div>

    <PageState v-if="loading" kind="loading" title="正在加载分类与标签" />
    <PageState
      v-else-if="loadError"
      kind="error"
      title="分类与标签加载失败"
      :description="loadError"
      action-label="重试"
      @action="load({ silent: false })"
    />

    <template v-else>
      <section class="block">
        <div class="block__head">
          <h2 class="block__title">分类（{{ categories.length }}）</h2>
          <button class="button" type="button" :disabled="busy" @click="addCategory">
            新建分类
          </button>
        </div>

        <p v-if="!categories.length" class="hint">还没有分类。</p>
        <p v-else-if="!filteredCategories.length" class="hint">没有匹配的分类。</p>
        <ul v-else class="list">
          <li v-for="item in filteredCategories" :key="item.id" class="item">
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

        <p v-if="!tags.length" class="hint">还没有标签。</p>
        <p v-else-if="!filteredTags.length" class="hint">没有匹配的标签。</p>
        <ul v-else class="list">
          <li v-for="item in filteredTags" :key="item.id" class="item">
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
    </template>

    <!-- 合并标签弹窗：直接下拉选目标，告别盲输 -->
    <dialog
      ref="mergeDialogRef"
      class="merge-dialog"
      closedby="any"
      aria-label="合并标签"
      @click="onMergeBackdropClick"
      @cancel.prevent="closeMergeDialog"
    >
      <div v-if="mergeSource" class="merge-dialog__panel">
        <h2 class="merge-dialog__title">合并标签「{{ mergeSource.name }}」</h2>
        <p class="merge-dialog__desc">
          将该标签下 <strong>{{ mergeSource.post_count }}</strong> 篇文章改挂到目标标签，随后删除
          「{{ mergeSource.name }}」。此操作不可撤销。
        </p>
        <label class="merge-dialog__field">
          <span class="merge-dialog__label">目标标签</span>
          <SelectField
            v-model="mergeTargetId"
            :options="mergeTargetOptions"
            placeholder="请选择目标标签"
          />
        </label>
        <div class="merge-dialog__actions">
          <button class="button button--sm" type="button" :disabled="busy" @click="closeMergeDialog">
            取消
          </button>
          <button
            class="button button--sm button--primary"
            type="button"
            :disabled="busy || !mergeTarget"
            @click="confirmMerge"
          >
            {{ busy ? '合并中…' : '确认合并' }}
          </button>
        </div>
      </div>
    </dialog>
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
.toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  margin-bottom: 1rem;
}

.toolbar__search {
  flex: 1 1 14rem;
  max-width: 22rem;
  min-width: 0;
}

.chip {
  padding: 0.28rem 0.75rem;
  font-size: var(--text-sm);
}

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
  flex-wrap: wrap;
  min-width: 0;
  align-items: baseline;
  gap: 0.45rem 0.55rem;
}

.item__name {
  font-size: var(--text-base);
  font-weight: 500;
  word-break: break-word;
}

/* slug 是会被写进链接的机器值，用等宽字 + 凹槽底与中文名区分 */
.item__slug {
  padding: 0.05rem 0.35rem;
  border-radius: 4px;
  background: var(--color-input);
  font-family: var(--font-mono);
  font-size: 0.6875rem;
  color: var(--color-text-dim);
  word-break: break-all;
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
  gap: 0.15rem;
}

@media (max-width: 48rem) {
  .toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.6rem;
  margin-bottom: 1rem;
}

.toolbar__search {
  flex: 1 1 14rem;
  max-width: 22rem;
  min-width: 0;
}

.chip {
  padding: 0.28rem 0.75rem;
  font-size: var(--text-sm);
}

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

.merge-dialog {
  width: min(28rem, calc(100vw - 2rem));
  margin: auto;
  padding: 0;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  background: var(--color-surface-modal);
  color: var(--color-text);
  box-shadow: var(--shadow-modal);
  overflow: visible;
}

.merge-dialog::backdrop {
  background: var(--color-overlay);
  backdrop-filter: blur(4px);
}

.merge-dialog__panel {
  padding: 1.25rem 1.35rem;
}

.merge-dialog__title {
  margin: 0 0 0.5rem;
  font-size: var(--text-base);
  font-weight: 600;
}

.merge-dialog__desc {
  margin: 0 0 1rem;
  font-size: var(--text-sm);
  line-height: 1.65;
  color: var(--color-text-muted);
}

.merge-dialog__field {
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
}

.merge-dialog__label {
  font-size: var(--text-xs);
  color: var(--color-text-muted);
}

.merge-dialog__actions {
  display: flex;
  justify-content: flex-end;
  gap: 0.6rem;
  margin-top: 1.15rem;
}
</style>
