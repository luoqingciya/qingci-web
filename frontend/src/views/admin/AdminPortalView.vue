<script setup lang="ts">
import { PanelsTopLeft } from '@lucide/vue'
import SelectField from '../../components/SelectField.vue'
import ConfigReview from '../../components/ConfigReview.vue'
import AdminListTools from '../../components/AdminListTools.vue'
import { useAdminPreference } from '../../composables/useAdminPreference'

import { useRoute } from 'vue-router'
import ShareLink from '../../components/ShareLink.vue'
import { homeUrl, portalHref } from '../../utils/nav'
import DomainLinks from '../../components/DomainLinks.vue'
import { hostname, matchesDomain } from '../../utils/domains'
import { computed, onMounted, reactive, ref } from 'vue'

import {
  createPortalItem,
  deletePortalItem,
  fetchAdminPortalItems,
  runHealthProbes,
  syncPortalServices,
  updatePortalItem,
  type PortalItem,
  type PortalItemPayload,
} from '../../api/platform'
import ContentPage from '../../components/ContentPage.vue'
import { useDialog } from '../../composables/useDialog'
import { useToast } from '../../composables/useToast'

const toast = useToast()
const dialog = useDialog()

const items = ref<PortalItem[]>([])
const loading = ref(true)
const saving = ref(false)
const dialogRef = ref<HTMLDialogElement | null>(null)
const editingId = ref<number | null>(null)

const form = reactive<PortalItemPayload>({
  name: '',
  description: '',
  url: '',
  icon: 'globe',
  category: '常用服务',
  visibility: 'public',
  open_in_new_tab: true,
  health_check_url: '',
  sort_order: 0,
  enabled: true,
})

async function load(): Promise<void> {
  loading.value = true
  try {
    items.value = await fetchAdminPortalItems()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '加载导航门户失败')
  } finally {
    loading.value = false
  }
}

function openCreate(): void {
  editingId.value = null
  Object.assign(form, {
    name: '',
    description: '',
    url: '',
    icon: 'globe',
    category: '常用服务',
    visibility: 'public',
    open_in_new_tab: true,
    health_check_url: '',
    sort_order: 0,
    enabled: true,
  })
  dialogRef.value?.showModal()
}

const review = ref<InstanceType<typeof ConfigReview>>()
let original: Record<string,unknown> = {}

function openEdit(item: PortalItem): void {
  editingId.value = item.id
  Object.assign(form, {
    name: item.name,
    description: item.description,
    url: item.url,
    icon: item.icon,
    category: item.category,
    visibility: item.visibility,
    open_in_new_tab: item.open_in_new_tab,
    health_check_url: item.health_check_url,
    sort_order: item.sort_order,
    enabled: item.enabled,
  })
  original = { ...form }
  dialogRef.value?.showModal()
}

async function submitForm(): Promise<void> {
  if (!form.name.trim() || !form.url.trim()) {
    toast.error('请填写名称和访问地址')
    return
  }
  if (editingId.value !== null && !await review.value?.review(original, { ...form })) return
  saving.value = true
  try {
    if (editingId.value === null) {
      await createPortalItem({ ...form })
      toast.success('已添加服务卡片')
    } else {
      await updatePortalItem(editingId.value, { ...form })
      toast.success('已更新服务卡片')
    }
    dialogRef.value?.close()
    await load()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '保存失败')
  } finally {
    saving.value = false
  }
}

async function handleDelete(item: PortalItem): Promise<void> {
  const ok = await dialog.confirm({
    title: '删除导航卡片',
    message: `确认删除「${item.name}」吗？`,
    confirmText: '确认删除',
    tone: 'danger',
  })
  if (!ok) return
  try {
    await deletePortalItem(item.id)
    toast.success('已删除')
    await load()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '删除失败')
  }
}

async function handleSync(): Promise<void> {
  try {
    const res = await syncPortalServices()
    toast.success(res.added > 0 ? `已从静态站点与反代同步 ${res.added} 个服务入口` : '没有可新增的服务入口')
    await load()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '同步失败')
  }
}

async function handleProbe(): Promise<void> {
  try {
    const res = await runHealthProbes()
    toast.success(`探测完成：反代 ${res.checked_proxies} 项 / 门户 ${res.checked_portal} 项`)
    await load()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '探测失败')
  }
}

onMounted(load)

const selected = ref<number[]>([])
const hidden = useAdminPreference<string[]>('portal-hidden', [])
const sort = useAdminPreference('portal-sort', '默认排序')

const route = useRoute()

const domain = computed(() => String(route.query.domain ?? ''))
const visible = computed(() => {
  const rows = items.value.filter(r => !domain.value || matchesDomain(domain.value, hostname(r.url)))
    .map(item => ({ ...item, href: portalHref(item.url) }))
  if (sort.value === '名称升序') return rows.sort((a,b) => a.name.localeCompare(b.name,'zh'))
  if (sort.value === '异常优先') return rows.sort((a,b) => Number(b.health_status === 'down') - Number(a.health_status === 'down'))
  return rows
})
function batchAction(id: number, action: string) {
  return updatePortalItem(id, { enabled:action === '启用' })
}
</script>

<template>
  <ContentPage area="admin" :data-list-ready="!loading" title="导航门户管理">
    <ConfigReview ref="review" />
    <div class="portal-admin">
      <header class="page-head">
        <div>
          <h1 class="page-title">个人服务导航门户</h1>
          <p class="muted">管理服务入口、可见范围和健康检查。</p>
        </div>
        <div class="head-actions">
          <a class="button" :href="homeUrl('/portal')" target="_blank" rel="noopener">预览门户 ↗</a>
          <button class="button" type="button" @click="handleProbe">立即探测</button>
          <button class="button" type="button" @click="handleSync">同步反代/静态站</button>
          <button class="button button--primary" type="button" @click="openCreate">新增卡片</button>
        </div>
      </header>

      <p v-if="domain">{{ domain }} · <RouterLink class="link" :to="route.path">清除域名筛选</RouterLink></p>
    <AdminListTools v-model:sort="sort" v-model:hidden="hidden" v-model:selected="selected"
      :ids="visible.map(i => i.id)" :sorts="['默认排序', '名称升序', '异常优先']" :columns="['分类', '可见性', '健康状态', '排序', '状态']"
      :actions="['启用', '停用']" :apply="batchAction" @reload="load()" />
      <section class="table-card">
        <p v-if="loading" class="empty-tip">加载中…</p>
        <p v-else-if="!items.length" class="empty-tip">暂无导航卡片，点击「新增卡片」或「同步反代/静态站」。</p>
        <p v-else-if="!visible.length" class="empty-tip">该域名暂无匹配记录。</p>
        <div v-else class="table-wrapper">
          <table class="data-table manage-list">
            <thead>
              <tr>
                <th>名称 / 地址</th>
                <th v-if="!hidden.includes('分类')">分类</th>
                <th v-if="!hidden.includes('可见性')">可见性</th>
                <th v-if="!hidden.includes('健康状态')">健康状态</th>
                <th v-if="!hidden.includes('排序')">排序</th>
                <th v-if="!hidden.includes('状态')">状态</th>
                <th>操作</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="item in visible" :key="item.id">
                <th>
                <input v-model="selected" class="row-check" type="checkbox" :value="item.id" :aria-label="'选择' + item.name" />
                  <div class="cell-title">{{ item.name }}</div>
                  <div class="muted cell-sub">
                    <ShareLink v-if="item.href" :url="item.href" :display="item.url" :label="item.name + '的地址'" />
                    <template v-else>{{ item.url }}</template>
                  </div>
                  <DomainLinks :domain="hostname(item.url)" from="portal" />
                </th>
                <td v-if="!hidden.includes('分类')" data-label="分类">{{ item.category }}</td>
                <td v-if="!hidden.includes('可见性')" data-label="可见性">
                  <span class="pill" :class="item.visibility === 'admin' ? 'pill--warn' : 'pill--ok'">
                    {{ item.visibility === 'admin' ? '仅管理员' : '公开' }}
                  </span>
                </td>
                <td v-if="!hidden.includes('健康状态')" data-label="健康状态">
                  <span v-if="!item.health_check_url" class="muted">未配置</span>
                  <span v-else class="pill" :class="item.health_status === 'up' ? 'pill--ok' : item.health_status === 'down' ? 'pill--danger' : 'pill--muted'">
                    {{ item.health_status === 'up' ? `在线 ${item.health_latency_ms ?? ''}ms` : item.health_status === 'down' ? '离线' : '待探测' }}
                  </span>
                </td>
                <td v-if="!hidden.includes('排序')" data-label="排序">{{ item.sort_order }}</td>
                <td v-if="!hidden.includes('状态')" data-label="状态">{{ item.enabled ? '启用' : '停用' }}</td>
                <td class="actions-cell">
                  <button class="link-btn" type="button" @click="openEdit(item)">编辑</button>
                  <button class="link-btn link-btn--danger" type="button" @click="handleDelete(item)">删除</button>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>
    </div>

    <dialog ref="dialogRef" class="modal" aria-labelledby="portal-dlg-title">
      <form class="modal__form" @submit.prevent="submitForm">
        <h2 id="portal-dlg-title" class="modal__title"><PanelsTopLeft aria-hidden="true" />{{ editingId === null ? '新增导航卡片' : '编辑导航卡片' }}</h2>
        <div class="form-row">
          <label class="field">
            <span>名称</span>
            <input v-model="form.name" class="input" required placeholder="例如：Alist 网盘" />
          </label>
          <label class="field">
            <span>分类</span>
            <input v-model="form.category" class="input" placeholder="常用服务 / 静态站点 / 自建服务" />
          </label>
        </div>
        <label class="field">
          <span>访问 URL（支持 http(s):// 或站内 / 路径）</span>
          <input v-model="form.url" class="input" required placeholder="https://pan.example.com" />
        </label>
        <label class="field">
          <span>简介（可选）</span>
          <input v-model="form.description" class="input" placeholder="一句话说明" />
        </label>
        <div class="form-row">
          <div class="field">
            <span>可见性</span>
            <SelectField v-model="form.visibility" aria-label="可见性"
                :options="[{ value:'public', label:'公开可见' }, { value:'admin', label:'仅管理员登录可见' }]" />
          </div>
          <label class="field">
            <span>排序权重（越小越靠前）</span>
            <input v-model.number="form.sort_order" class="input" type="number" />
          </label>
        </div>
        <label class="field">
          <span>健康探测 URL（可选，由 Rust 网关每 60s 巡检）</span>
          <input v-model="form.health_check_url" class="input" placeholder="http://127.0.0.1:5244/ping" />
        </label>
        <div class="checks-row">
          <label class="check"><input v-model="form.enabled" type="checkbox" /> <span>启用显示</span></label>
          <label class="check"><input v-model="form.open_in_new_tab" type="checkbox" /> <span>新标签打开</span></label>
        </div>
        <div class="modal__actions">
          <button class="button" type="button" @click="dialogRef?.close()">取消</button>
          <button class="button button--primary" type="submit" :disabled="saving">{{ saving ? '保存中…' : '保存' }}</button>
        </div>
      </form>
    </dialog>
  </ContentPage>
</template>

<style scoped>
.portal-admin { display: flex; flex-direction: column; gap: 1.15rem; }
.page-head { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: flex-start; gap: 1rem; }
.page-title { margin: 0; font-size: 1.5rem; font-weight: 600; }
.head-actions { display: flex; flex-wrap: wrap; gap: 0.55rem; }
.muted { color: var(--color-text-muted); font-size: var(--text-xs); margin: 0.3rem 0 0; }
.table-card { min-width:0; border-top:1px solid var(--color-border); }
.empty-tip { text-align: center; padding: 2rem; color: var(--color-text-muted); }
.table-wrapper { overflow-x: auto; }
.data-table { width: 100%; border-collapse: collapse; font-size: var(--text-sm); }
.data-table th, .data-table td { padding: 0.7rem 0.6rem; border-bottom: 1px solid var(--color-border-soft); text-align: left; }
.cell-title { font-weight: 600; }
.cell-sub { overflow-wrap: anywhere; font-size: var(--text-xs); margin: 0.15rem 0 0; }
.link-btn { background: none; border: none; padding: 0; color: var(--color-accent); font-size: var(--text-xs); cursor: pointer; }
.link-btn--danger { color: var(--color-danger); }
.pill { display: inline-flex; padding: 0.15rem 0.5rem; border-radius: var(--radius-pill); font-size: 0.72rem; }
.pill--ok { background: var(--color-ok-bg); color: var(--color-ok); }
.pill--warn { background: var(--color-warn-bg); color: var(--color-warn); }
.pill--danger { background: var(--color-danger-bg); color: var(--color-danger); }
.pill--muted { background: var(--color-surface-soft); color: var(--color-text-muted); }
.modal { width: min(560px, calc(100vw - 2rem)); padding: 0; border: 1px solid var(--color-border); border-radius: 14px; background: var(--color-surface-modal); color: var(--color-text); }
.modal::backdrop { background: var(--color-overlay); }
.modal__form { display: flex; flex-direction: column; gap: 0.85rem; padding: 1.35rem; }
.modal__title { margin: 0; font-size: 1.15rem; }
.form-row { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 0.8rem; }
.field { display: flex; flex-direction: column; gap: 0.3rem; font-size: var(--text-xs); color: var(--color-text-secondary); }
.checks-row { display: flex; gap: 1rem; font-size: var(--text-xs); }
.check { display: inline-flex; align-items: center; gap: 0.4rem; }
.modal__actions { display: flex; justify-content: flex-end; gap: 0.6rem; }
</style>
