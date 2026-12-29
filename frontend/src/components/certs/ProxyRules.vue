<script setup lang="ts">
import { computed, ref } from 'vue'
import { Network } from '@lucide/vue'
import { createProxyRule, updateProxyRule, deleteProxyRule, type ProxyRule } from '../../api/ssl'
import { runHealthProbes } from '../../api/platform'
import { useDialog } from '../../composables/useDialog'
import { useToast } from '../../composables/useToast'
import { matchesDomain } from '../../utils/domains'
import PageState from '../PageState.vue'
import ConfigReview from '../ConfigReview.vue'
import DomainLinks from '../DomainLinks.vue'
import { useCertDialog } from './useCertActions'

const props = defineProps<{ active: boolean; rules: ProxyRule[]; domain: string; reload: () => Promise<void> }>()
const matchingRules = computed(() => props.rules.filter(r => !props.domain || matchesDomain(props.domain, r.domain)))
const toast = useToast()
const dialog = useDialog()
const review = ref<InstanceType<typeof ConfigReview>>()
const { modal, visible, show, onClose, saving, save } = useCertDialog(props.reload)
const probing = ref(false)
const editingProxyId = ref<number>()
const proxyForm = ref(proxyDraft())
let original: Record<string, unknown> = {}

function proxyDraft(rule?: ProxyRule) {
  return {
    name: rule?.name ?? '',
    domain: rule?.domain ?? '',
    upstream_url: rule?.upstream_url ?? 'http://127.0.0.1:',
    enabled: rule?.enabled ?? true,
    websocket: rule?.websocket ?? true,
    client_max_body_mb: rule?.client_max_body_mb ?? 50,
    require_auth: rule?.require_auth ?? false,
    health_check_path: rule?.health_check_path ?? '',
    remark: rule?.remark ?? '',
  }
}

function open(rule?: ProxyRule) {
  editingProxyId.value = rule?.id
  proxyForm.value = proxyDraft(rule)
  original = { ...proxyForm.value }
  void show()
}

async function triggerProbesNow() {
  if (probing.value) return
  probing.value = true
  try {
    const res = await runHealthProbes()
    toast.success(`探测完成：反代 ${res.checked_proxies} 项`)
    await props.reload()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '探测失败')
  } finally {
    probing.value = false
  }
}

async function submitProxyForm() {
  const form = proxyForm.value
  const id = editingProxyId.value
  const payload = {
    ...form,
    name: form.name.trim(),
    domain: form.domain.trim(),
    upstream_url: form.upstream_url.trim(),
    client_max_body_mb: Number(form.client_max_body_mb) || 50,
    health_check_path: form.health_check_path.trim(),
    remark: form.remark.trim(),
  }
  if (!payload.name || !payload.domain || !payload.upstream_url) {
    toast.error('请填写规则名称、域名和上游地址')
    return
  }
  if (id !== undefined && !await review.value?.review(original, payload)) return
  await save(async () => {
    if (id === undefined) {
      await createProxyRule(payload)
      return '反向代理规则已创建并重载 Nginx'
    }
    await updateProxyRule(id, payload)
    return '反向代理规则已更新并重载 Nginx'
  }, '保存反代规则失败')
}

async function toggleProxyRule(rule: ProxyRule): Promise<void> {
  if (!await review.value?.review({enabled:rule.enabled}, {enabled:!rule.enabled})) return
  try {
    await updateProxyRule(rule.id, { enabled: !rule.enabled })
    toast.success(rule.enabled ? '已停用反代规则' : '已启用反代规则')
    await props.reload()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '切换状态失败')
  }
}

async function handleDeleteProxy(rule: ProxyRule): Promise<void> {
  const ok = await dialog.confirm({
    title: `删除反向代理规则「${rule.name}」？`,
    message: `将移除 ${rule.domain} → ${rule.upstream_url} 的转发规则并重载 Nginx。`,
    tone: 'danger',
    confirmText: '确认删除',
  })
  if (!ok) return
  try {
    await deleteProxyRule(rule.id)
    toast.success('反向代理规则已删除')
    await props.reload()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '删除反代规则失败')
  }
}
</script>

<template>
  <ConfigReview v-if="active" ref="review" />
  <section v-if="active" class="card panel-block cert-panel">
    <div class="toolbar">
      <span class="muted">将同机其他服务（如 Alist / Uptime Kuma）绑定到独立域名，自动复用匹配的 SSL 证书并重载 Nginx。</span>
      <button class="button button--sm button--primary" type="button" @click="open()">
        新增反代规则
      </button>
    </div>
    <PageState v-if="!matchingRules.length" kind="empty" title="暂无反向代理规则" />
    <div v-else class="table-wrapper">
      <table class="data-table">
        <thead>
          <tr>
            <th>名称</th>
            <th>域名</th>
            <th>上游地址</th>
            <th>WebSocket / 上传 / 鉴权</th>
            <th>健康状态</th>
            <th>状态</th>
            <th>操作</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="rule in matchingRules" :key="rule.id">
            <th scope="row" data-label="名称">
              <strong>{{ rule.name }}</strong>
              <p v-if="rule.remark" class="muted" style="margin: 0.15rem 0 0; font-size: 0.72rem;">{{ rule.remark }}</p>
            </th>
            <td data-label="域名"><code>{{ rule.domain }}</code><DomainLinks :domain="rule.domain" from="proxy" /></td>
            <td data-label="上游地址"><code>{{ rule.upstream_url }}</code></td>
            <td data-label="配置">
              {{ rule.websocket ? 'WS' : 'HTTP' }} · ≤ {{ rule.client_max_body_mb }} MB
              <span v-if="rule.require_auth" class="pill pill--warn" style="margin-left: 0.35rem;">SSO 鉴权</span>
            </td>
            <td data-label="健康">
              <span
                class="pill"
                :class="rule.health_status === 'up' ? 'pill--ok' : rule.health_status === 'down' ? 'pill--danger' : 'pill--muted'"
              >
                {{ rule.health_status === 'up' ? `在线 ${rule.health_latency_ms ?? ''}ms` : rule.health_status === 'down' ? '离线' : '待探测' }}
              </span>
            </td>
            <td data-label="状态">
              <span class="pill" :class="rule.enabled ? 'pill--ok' : 'pill--muted'">
                {{ rule.enabled ? '已启用' : '已停用' }}
              </span>
            </td>
            <td class="actions-cell" data-label="操作">
              <button class="link-btn" type="button" :disabled="probing" @click="triggerProbesNow">探测</button>
              <button class="link-btn" type="button" @click="toggleProxyRule(rule)">
                {{ rule.enabled ? '停用' : '启用' }}
              </button>
              <button class="link-btn" type="button" @click="open(rule)">编辑</button>
              <button class="link-btn link-btn--danger" type="button" @click="handleDeleteProxy(rule)">删除</button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
  </section>

  <dialog v-if="visible" ref="modal" @close="onClose" class="cert-dialog modal" aria-labelledby="proxy-dialog-title">
    <form class="modal__form" @submit.prevent="submitProxyForm">
      <h2 id="proxy-dialog-title" class="modal__title"><Network aria-hidden="true" />{{ editingProxyId === undefined ? '新增反向代理规则' : '编辑反向代理规则' }}</h2>
      <label class="field">
        <span>规则名称</span>
        <input v-model="proxyForm.name" class="input" type="text" placeholder="例如：Alist 网盘" required />
      </label>
      <div class="form-row">
        <label class="field">
          <span>访问域名</span>
          <input v-model="proxyForm.domain" class="input" type="text" placeholder="pan.example.com" required />
        </label>
        <label class="field">
          <span>最大上传体积 (MB)</span>
          <input v-model.number="proxyForm.client_max_body_mb" class="input" type="number" min="1" max="2048" />
        </label>
      </div>
      <label class="field">
        <span>上游目标地址</span>
        <input v-model="proxyForm.upstream_url" class="input code-area" type="url" placeholder="http://127.0.0.1:5244" required />
      </label>
      <label class="field">
        <span>健康探测路径（可选，如 <code>/health</code>，留空探测根路径）</span>
        <input v-model="proxyForm.health_check_path" class="input" type="text" placeholder="/health" />
      </label>
      <label class="field">
        <span>备注（可选）</span>
        <input v-model="proxyForm.remark" class="input" type="text" placeholder="用途说明" />
      </label>
      <div class="checks-row">
        <label class="check"><input v-model="proxyForm.enabled" type="checkbox" /> <span>立即启用</span></label>
        <label class="check"><input v-model="proxyForm.websocket" type="checkbox" /> <span>透传 WebSocket</span></label>
        <label class="check"><input v-model="proxyForm.require_auth" type="checkbox" /> <span>统一 SSO 登录保护 (auth_request)</span></label>
      </div>
      <div class="modal__actions">
        <button class="button" type="button" @click="modal?.close()">取消</button>
        <button class="button button--primary" type="submit" :disabled="saving">
          {{ saving ? '保存中…' : '保存并重载' }}
        </button>
      </div>
    </form>
  </dialog>
</template>
