<script setup lang="ts">
import { ArrowRight, CircleAlert, Pause, Pencil, Play, Route, Trash2 } from '@lucide/vue'
import { computed, nextTick, onMounted, ref } from 'vue'

import {
  createRedirect, deleteRedirect, fetchRedirects, updateRedirect,
  type RedirectReload, type RedirectRule, type RedirectRulePayload,
} from '../api/platform'
import { useDialog } from '../composables/useDialog'
import { useToast } from '../composables/useToast'
import { matchesDomain } from '../utils/domains'
import PageState from './PageState.vue'
import SelectField from './SelectField.vue'
import { redirectErrors } from './redirectRules'

const props = defineProps<{ domain: string }>()
const dialog = useDialog()
const toast = useToast()
const rules = ref<RedirectRule[]>([])
const loading = ref(false)
const saving = ref(false)
const busy = computed(() => loading.value || saving.value)
const error = ref('')
const warning = ref('')
const query = ref('')
const filtered = computed(() => {
  const term = query.value.trim().toLowerCase()
  return rules.value.filter(r => (!props.domain || matchesDomain(props.domain, r.domain)) &&
    (!term || [r.name, r.domain, r.source_path, r.target_url, r.remark].some(v => v.toLowerCase().includes(term))))
})

async function load() {
  if (busy.value) return
  loading.value = true
  error.value = ''
  try {
    rules.value = await fetchRedirects()
  } catch (e) {
    error.value = e instanceof Error ? e.message : '请稍后重试。'
  } finally {
    loading.value = false
  }
}

const editor = ref<HTMLDialogElement>()
const editing = ref<number | null>(null)
const wholeDomain = ref(false)
const draft = ref<RedirectRulePayload>(initialDraft())
const submitted = ref(false)
const formError = ref('')
const payload = computed<RedirectRulePayload>(() => ({
  name: draft.value.name.trim(),
  domain: draft.value.domain.trim().toLowerCase(),
  source_path: wholeDomain.value ? '/*' : draft.value.source_path.trim(),
  target_url: draft.value.target_url.trim(),
  status_code: draft.value.status_code,
  enabled: draft.value.enabled,
  remark: draft.value.remark.trim(),
}))
const errors = computed(() => {
  if (!submitted.value) return {}
  const fields = redirectErrors(payload.value)
  if (!wholeDomain.value && payload.value.source_path === '/*') {
    fields.source_path = '如需匹配所有路径，请选择「整域名」。'
  }
  return fields
})

function initialDraft(): RedirectRulePayload {
  return {
    name: '', domain: props.domain.startsWith('*.') ? '' : props.domain, source_path: '/',
    target_url: '', status_code: 302, enabled: true, remark: '',
  }
}

async function open(rule?: RedirectRule) {
  if (busy.value) return
  editing.value = rule?.id ?? null
  wholeDomain.value = rule?.source_path === '/*'
  draft.value = rule ? { ...rule, source_path: wholeDomain.value ? '/' : rule.source_path } : initialDraft()
  formError.value = ''
  submitted.value = false
  await nextTick()
  editor.value?.showModal()
}

function report(result: RedirectReload, action: string) {
  // 数据库写入成功和 Nginx 生效是两步，未重载须给出持久可见的提示。
  warning.value = result.reload_ok ? '' : result.reload_message || '暂时无法确认 Nginx 是否生效，请核对重载状态。'
  if (result.reload_ok) toast.success(action + '，' + (result.reload_message || '已重载 Nginx'))
}

async function save() {
  if (busy.value) return
  submitted.value = true
  formError.value = ''
  if (Object.keys(errors.value).length) {
    await nextTick()
    editor.value?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus()
    return
  }
  saving.value = true
  try {
    const rule = editing.value === null
      ? await createRedirect(payload.value)
      : await updateRedirect(editing.value, payload.value)
    query.value = ''
    rules.value = [rule, ...rules.value.filter(r => r.id !== rule.id)]
    editor.value?.close()
    report(rule, '规则已保存')
  } catch (e) {
    formError.value = e instanceof Error ? e.message : '保存失败，请重试。'
    await nextTick()
    editor.value?.querySelector<HTMLElement>('[role="alert"]')?.focus()
  } finally {
    saving.value = false
  }
}

async function toggle(rule: RedirectRule) {
  if (busy.value) return
  saving.value = true
  try {
    const next = await updateRedirect(rule.id, { enabled: !rule.enabled })
    rules.value = rules.value.map(r => r.id === rule.id ? next : r)
    report(next, next.enabled ? '规则已启用' : '规则已暂停')
  } catch (e) {
    toast.error(e instanceof Error ? e.message : '更新规则失败')
  } finally {
    saving.value = false
  }
}

async function remove(rule: RedirectRule) {
  if (busy.value || !await dialog.confirm({
    title: '删除重定向规则？', message: '将移除「' + rule.name + '」，此操作无法撤销。',
    tone: 'danger', confirmText: '确认删除',
  })) return
  saving.value = true
  try {
    const result = await deleteRedirect(rule.id)
    rules.value = rules.value.filter(r => r.id !== rule.id)
    report(result, '规则已删除')
  } catch (e) {
    toast.error(e instanceof Error ? e.message : '删除失败')
  } finally {
    saving.value = false
  }
}

onMounted(load)
defineExpose({ open, load, loading, busy, error })
</script>

<template>
  <section class="card rules" aria-label="重定向规则列表" :aria-busy="busy">
    <p v-if="warning" class="warning" role="alert">
      <CircleAlert :size="18" aria-hidden="true" />
      <span><strong>变更已保存，尚未确认生效</strong>{{ warning }}</span>
    </p>
    <PageState v-if="loading && !rules.length" kind="loading" title="正在加载重定向规则" />
    <PageState v-else-if="error" kind="error" title="无法加载重定向规则" :description="error" action-label="重试" @action="load" />
    <PageState v-else-if="!rules.length" :icon="Route" kind="empty" title="暂无重定向规则"
      description="将旧链接或整个域名的访问引导到新地址。建议先用 302 临时跳转测试，确认后再改为 301。" />
    <template v-else>
      <div class="tools">
        <input v-model="query" class="input" type="search" aria-label="搜索重定向规则" placeholder="搜索名称、域名或路径" />
        <span role="status">共 {{ filtered.length }} 条规则</span>
      </div>
      <PageState v-if="!filtered.length" kind="empty" title="没有匹配的重定向规则" description="请调整搜索词或域名筛选。" />
      <ul v-else>
        <li v-for="r in filtered" :key="r.id" :aria-label="r.name">
          <div class="identity">
            <strong>{{ r.name }}</strong>
            <span class="state" :class="{ enabled: r.enabled }">{{ r.enabled ? '已启用' : '已暂停' }}</span>
            <span>{{ r.status_code === 301 ? '301 永久' : '302 临时' }}</span>
            <span>{{ r.source_path === '/*' ? '整域名' : '精确路径' }}</span>
          </div>
          <div class="path">
            <code>{{ r.domain }}{{ r.source_path }}</code>
            <ArrowRight :size="16" aria-label="跳转到" />
            <code>{{ r.target_url }}</code>
          </div>
          <p v-if="r.remark" class="remark">{{ r.remark }}</p>
          <div class="actions" role="group" :aria-label="r.name + '的操作'">
            <button class="link-btn" type="button" :disabled="busy" @click="open(r)">
              <Pencil :size="15" aria-hidden="true" />编辑
            </button>
            <button class="link-btn" type="button" :disabled="busy" @click="toggle(r)">
              <component :is="r.enabled ? Pause : Play" :size="15" aria-hidden="true" />{{ r.enabled ? '暂停' : '启用' }}
            </button>
            <button class="link-btn delete" type="button" :disabled="busy" @click="remove(r)">
              <Trash2 :size="15" aria-hidden="true" />删除
            </button>
          </div>
        </li>
      </ul>
    </template>
  </section>

  <dialog ref="editor" class="modal admin-modal" aria-labelledby="redirect-title" @cancel="saving && $event.preventDefault()">
    <form class="modal__form" novalidate @submit.prevent="save" @input="formError = ''">
      <h2 id="redirect-title" class="modal__title">
        <Route aria-hidden="true" />{{ editing === null ? '新增重定向规则' : '编辑重定向规则' }}
      </h2>
      <p v-if="formError" role="alert" tabindex="-1" class="issue">{{ formError }}</p>
      <div class="form-row">
        <label class="field">规则名称
          <input v-model="draft.name" class="input" required autofocus placeholder="旧博客迁移" maxlength="80"
            :aria-invalid="!!errors.name" :aria-describedby="errors.name && 'rd-name-error'" />
          <span v-if="errors.name" id="rd-name-error" class="issue">{{ errors.name }}</span>
        </label>
        <div class="field">
          <label for="rd-code">状态码</label>
          <SelectField id="rd-code" v-model="draft.status_code" aria-label="状态码" :options="[
            { value: 302, label: '302 临时跳转' }, { value: 301, label: '301 永久跳转' },
          ]" />
        </div>
      </div>
      <fieldset class="scope">
        <legend>匹配范围</legend>
        <label><input v-model="wholeDomain" type="radio" name="scope" :value="false" />精确路径</label>
        <label><input v-model="wholeDomain" type="radio" name="scope" :value="true" />整域名</label>
      </fieldset>
      <div class="form-row" :class="{ full: wholeDomain }">
        <label class="field">来源域名
          <input v-model="draft.domain" class="input" required placeholder="old.example.com" spellcheck="false" autocapitalize="none" maxlength="253"
            :aria-invalid="!!errors.domain" :aria-describedby="errors.domain && 'rd-domain-error'" />
          <span v-if="errors.domain" id="rd-domain-error" class="issue">{{ errors.domain }}</span>
        </label>
        <label v-if="!wholeDomain" class="field">源路径
          <input v-model="draft.source_path" class="input" required placeholder="/old" spellcheck="false" autocapitalize="none"
            :aria-invalid="!!errors.source_path" :aria-describedby="errors.source_path && 'rd-path-error'" />
          <span v-if="errors.source_path" id="rd-path-error" class="issue">{{ errors.source_path }}</span>
        </label>
      </div>
      <label class="field">目标地址
        <input v-model="draft.target_url" class="input" required autocapitalize="none" spellcheck="false"
          :placeholder="wholeDomain ? 'https://new.example.com' : '/new 或 https://new.example.com'"
          :aria-invalid="!!errors.target_url" :aria-describedby="errors.target_url && 'rd-target-error'" />
        <span v-if="errors.target_url" id="rd-target-error" class="issue">{{ errors.target_url }}</span>
      </label>
      <div class="preview">
        <div class="path" role="group" aria-label="跳转预览">
          <code>{{ payload.domain || 'old.example.com' }}{{ payload.source_path }}</code>
          <ArrowRight :size="16" aria-label="跳转到" />
          <code>{{ payload.target_url || '目标地址' }}</code>
        </div>
        <p>{{ wholeDomain ? '精确路径优先。除系统保留路径外，其余请求统一跳转，不附带原路径和参数。' : '区分大小写，/ 只匹配首页。不会附带原查询参数。' }}</p>
        <p v-if="draft.status_code === 301" class="caution">浏览器可能缓存永久跳转，测试时建议先选 302。</p>
      </div>
      <label class="field">备注（可选）
        <input v-model="draft.remark" class="input" maxlength="255" placeholder="记录迁移原因或用途" />
      </label>
      <div class="modal__actions">
        <label class="check"><input v-model="draft.enabled" class="admin-switch" type="checkbox" role="switch" />启用</label>
        <button class="button" type="button" :disabled="saving" @click="editor?.close()">取消</button>
        <button class="button button--primary" type="submit" :disabled="saving">{{ saving ? '保存中…' : '保存' }}</button>
      </div>
    </form>
  </dialog>
</template>

<style scoped>
.rules {
  container-type: inline-size;
  padding: clamp(1rem, 2vw, 1.45rem);
  font-size: var(--text-sm);
  overflow-wrap: anywhere;
}
.warning {
  display: flex;
  align-items: flex-start;
  gap: .65rem;
  margin: 0 0 1rem;
  padding: .8rem 1rem;
  color: var(--color-warn);
  background: var(--color-warn-bg);
  border-radius: var(--radius-sm);
}
.warning svg { flex: none; margin-top: .2rem; }
.warning strong { display: block; }
.tools, .identity, .actions, .link-btn, .modal__actions, .check, .scope label {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: .55rem;
}
.tools { justify-content: space-between; padding-bottom: 1rem; color: var(--color-text-muted); }
.tools input { width: min(100%, 20rem); font-size: max(16px, var(--text-sm)); }
ul { padding: 0; margin: 0; list-style: none; }
li {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  gap: .4rem 1.5rem;
  align-items: center;
  border-top: 1px solid var(--color-border-soft);
  padding-block: 1.2rem;
}
li:last-child { padding-bottom: .25rem; }
.identity, .remark { color: var(--color-text-muted); font-size: var(--text-xs); }
.identity { gap: .25rem 1rem; }
.identity strong { font-size: var(--text-base); color: var(--color-text); }
.state { display: inline-flex; align-items: center; gap: .35rem; }
.state::before { content: ''; background: currentColor; width: .43rem; height: .43rem; border-radius: 50%; }
.enabled { color: var(--color-ok); }
.path { display: flex; align-items: baseline; gap: .5rem; min-width: 0; color: var(--color-text-secondary); }
.path svg { flex: none; color: var(--color-accent); align-self: center; }
.path code { min-width: 0; overflow-wrap: anywhere; font-family: var(--font-mono); }
.path code:first-child { color: var(--color-accent); }
.remark { grid-column: 1; margin: 0; }
.actions { grid-column: 2; grid-row: 1 / 3; }
.link-btn { border: 0; background: transparent; gap: .4rem; color: var(--color-text-secondary); font-size: inherit; }
.link-btn:not(:disabled):hover { color: var(--color-accent); }
.link-btn.delete { color: var(--color-danger); }
.link-btn:disabled { opacity: .55; cursor: wait; }
@container (max-width: 44rem) {
  li { grid-template-columns: minmax(0, 1fr); gap: .6rem; }
  .actions { grid-column: 1; grid-row: auto; gap: .7rem; }
  .actions .link-btn { min-height: 44px; }
  .tools input { flex: 1 1 11rem; min-width: 0; }
}
@container (max-width: 33rem) {
  .path { flex-direction: column; align-items: stretch; gap: .15rem; }
  .path svg { align-self: flex-start; transform: rotate(90deg); }
}

.admin-modal.modal { padding: 0; }
.modal__form, .field { display: flex; flex-direction: column; }
.field { color: var(--color-text-secondary); }
.form-row { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); }
.form-row.full { grid-template-columns: minmax(0, 1fr); }
.field .input { min-width: 0; }
.scope {
  display: flex;
  gap: .25rem 1.4rem;
  flex-wrap: wrap;
  color: var(--color-text-secondary);
  padding: 0;
  border: none;
  margin: 0;
  font-size: var(--text-sm);
  min-width: 0;
}
.scope legend { float: left; line-height: 2.75rem; padding: 0; margin-right: 1.25rem; }
.scope label { min-height: 2.75rem; cursor: pointer; }
.scope label:has(:checked) { color: var(--color-accent); }
.preview {
  padding: .8rem 1rem;
  border-radius: var(--radius-sm);
  background: var(--color-input);
  color: var(--color-text-muted);
  font-size: var(--text-xs);
}
.preview p { margin: .4rem 0 0; }
.caution { color: var(--color-warn); }
.issue { margin: 0; color: var(--color-danger); font-size: var(--text-sm); }
.modal__actions { justify-content: flex-end; }
.check { margin-right: auto; }
@media(max-width: 36rem) {
  .scope legend { float: none; }
  .preview .path { flex-direction: column; gap: .15rem; align-items: stretch; }
  .preview .path svg { align-self: flex-start; transform: rotate(90deg); }
  .modal__actions .button { padding-inline: .75rem; }
}
</style>
