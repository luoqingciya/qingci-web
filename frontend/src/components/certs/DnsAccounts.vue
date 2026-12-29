<script setup lang="ts">
import { computed, reactive, shallowRef } from 'vue'
import { Globe2 } from '@lucide/vue'
import SelectField from '../SelectField.vue'
import PageState from '../PageState.vue'
import {
  createDnsAccount, updateDnsAccount, deleteDnsAccount, verifyDnsAccount,
  type DnsAccount, type DnsProviderCode, type SslOverview,
} from '../../api/ssl'
import { useDialog } from '../../composables/useDialog'
import { useToast } from '../../composables/useToast'
import { formatDateTime } from '../../utils/format'
import { dnsCredentials } from './certificates'
import { useCertDialog, useRecordAction } from './useCertActions'

const props = defineProps<{ active: boolean; overview: SslOverview; reload: () => Promise<void> }>()
const toast = useToast()
const dialog = useDialog()
const editingDnsAccount = shallowRef<DnsAccount>()
const dnsForm = reactive({
  name: '',
  provider: 'huawei' as DnsProviderCode,
  remark: '',
  credentials: {} as Record<string, string>,
})
const { modal, visible, show, onClose, saving, save } = useCertDialog(props.reload, () => {
  dnsForm.credentials = {}
})
const currentDnsProviderMeta = computed(() =>
  props.overview.dns_providers.find(p => p.code === dnsForm.provider),
)

function open(acc?: DnsAccount) {
  editingDnsAccount.value = acc
  dnsForm.name = acc?.name ?? ''
  dnsForm.provider = acc?.provider ?? 'huawei'
  dnsForm.remark = acc?.remark ?? ''
  onDnsProviderChange()
  void show()
}

function onDnsProviderChange() {
  dnsForm.credentials = dnsCredentials(currentDnsProviderMeta.value, editingDnsAccount.value)
}

function submitDnsForm() {
  return save(async () => {
    const payload = {
      name: dnsForm.name.trim(),
      provider: dnsForm.provider,
      credentials: { ...dnsForm.credentials },
      remark: dnsForm.remark.trim(),
    }
    if (!payload.name) throw new Error('请填写 DNS 账户名称')
    if (editingDnsAccount.value) {
      await updateDnsAccount(editingDnsAccount.value.id, payload)
      return 'DNS 账户已更新'
    }
    await createDnsAccount(payload)
    return 'DNS 账户已创建'
  }, '保存 DNS 账户失败')
}

const { pending: verifyingIds, run: handleVerifyDns } = useRecordAction(async (acc: DnsAccount) => {
  const result = await verifyDnsAccount(acc.id)
  return result.message
}, '验证失败', props.reload)

async function handleDeleteDns(acc: DnsAccount): Promise<void> {
  const confirmed = await dialog.confirm({
    title: '删除 DNS 账户',
    message: `确认删除 DNS 账户「${acc.name}」吗？`,
    confirmText: '确认删除',
    tone: 'danger',
  })
  if (!confirmed) return
  try {
    await deleteDnsAccount(acc.id)
    toast.success('DNS 账户已删除')
    await props.reload()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '删除失败')
  }
}
</script>

<template>
  <section v-if="active" class="card panel-block cert-panel">
    <div class="toolbar">
      <p class="muted" style="margin: 0">
        凭据经 <code>FERNET_KEY</code> 加密存储，接口永不回显明文。支持华为云 DNS、自定义 Webhook、Cloudflare、阿里云 DNS、腾讯云 DNSPod。
      </p>
      <button class="button button--primary button--sm" type="button" @click="open()">新增 DNS 账户</button>
    </div>

    <PageState v-if="!overview.dns_accounts.length" kind="empty" title="尚未添加任何 DNS 账户" />

    <div v-else class="table-wrapper" tabindex="0" role="region" aria-label="DNS 账户列表">
      <table class="data-table">
        <thead>
          <tr>
            <th>名称</th>
            <th>服务商</th>
            <th>配置摘要</th>
            <th>验证状态</th>
            <th class="num-col">引用</th>
            <th class="actions-head">操作</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="acc in overview.dns_accounts" :key="acc.id">
            <th>
              <div class="cell-title">{{ acc.name }}</div>
              <div v-if="acc.remark" class="muted cell-sub">{{ acc.remark }}</div>
            </th>
            <td data-label="服务商"><span class="pill pill--info">{{ acc.provider_label }}</span></td>
            <td data-label="配置摘要">
              <div v-for="(val, key) in acc.public_fields" :key="key" class="cell-sub muted">
                <template v-if="val">{{ key }}: {{ val }}</template>
              </div>
              <div v-for="(val, key) in acc.masked_secrets" :key="key" class="cell-sub muted">
                {{ key }}: <code>{{ val }}</code>
              </div>
            </td>
            <td data-label="验证状态">
              <span v-if="acc.last_verify_error" class="pill pill--danger" :title="acc.last_verify_error">验证失败</span>
              <span v-else-if="acc.last_verified_at" class="pill pill--ok">已验证</span>
              <span v-else class="pill pill--muted">未验证</span>
              <div v-if="acc.last_verified_at" class="muted cell-sub">{{ formatDateTime(acc.last_verified_at) }}</div>
            </td>
            <td class="num-col" data-label="引用">{{ acc.ref_count }}</td>
            <td class="actions-cell" data-label="操作">
              <button
                class="link-btn"
                type="button"
                :disabled="verifyingIds.has(acc.id)"
                @click="handleVerifyDns(acc)"
              >
                {{ verifyingIds.has(acc.id) ? '验证中…' : '测试验证' }}
              </button>
              <button class="link-btn" type="button" @click="open(acc)">编辑</button>
              <button class="link-btn link-btn--danger" type="button" @click="handleDeleteDns(acc)">删除</button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
  </section>

  <dialog v-if="visible" ref="modal" @close="onClose" class="cert-dialog modal" aria-labelledby="dns-dialog-title">
    <form class="modal__form" @submit.prevent="submitDnsForm">
      <h2 id="dns-dialog-title" class="modal__title"><Globe2 aria-hidden="true" />{{ !editingDnsAccount ? '新增 DNS 账户' : '编辑 DNS 账户' }}</h2>
      <div class="form-row">
        <label class="field">
          <span>账户名称</span>
          <input v-model="dnsForm.name" class="input" type="text" placeholder="例如：华为云主账户" autofocus required />
        </label>
        <div class="field">
          <span>DNS 服务商</span>
          <SelectField v-model="dnsForm.provider" aria-label="DNS 服务商" @change="onDnsProviderChange"
              :options="(overview?.dns_providers ?? []).map(p => ({ value:p.code, label:p.label }))" />
        </div>
      </div>
      <p v-if="currentDnsProviderMeta" class="muted" style="margin: 0; font-size: var(--text-xs)">
        {{ currentDnsProviderMeta.description }}
      </p>

      <template v-for="field in currentDnsProviderMeta?.fields ?? []" :key="field.key">
        <label class="field">
          <span>
            {{ field.label }}
            <template v-if="editingDnsAccount?.provider === dnsForm.provider && field.secret && editingDnsAccount.configured_secret_fields.includes(field.key)">
              <em class="muted">（已配置 {{ editingDnsAccount.masked_secrets[field.key] }}，留空保留原值）</em>
            </template>
          </span>
          <input
            v-model="dnsForm.credentials[field.key]"
            class="input"
            :type="field.secret ? 'password' : 'text'"
            :placeholder="field.placeholder || ''"
            :autocomplete="field.secret ? 'new-password' : 'off'"
          />
        </label>
      </template>

      <div v-if="dnsForm.provider === 'webhook'" class="webhook-hint">
        <strong>Webhook 回调 JSON 约定</strong>
        <p>服务端 POST JSON 到回调 URL，返回 HTTP 2xx 视为成功：</p>
        <pre>{
"action": "verify"
}
{
"action": "present",
"fqdn": "_acme-challenge.example.com",
"domain": "example.com",
"value": "..."
}
{
"action": "cleanup",
"fqdn": "_acme-challenge.example.com",
"domain": "example.com",
"value": "...",
"record_id": "..."
}</pre>
      </div>

      <label class="field">
        <span>备注（可选）</span>
        <input v-model="dnsForm.remark" class="input" type="text" placeholder="用途说明" />
      </label>
      <div class="modal__actions">
        <button class="button" type="button" @click="modal?.close()">取消</button>
        <button class="button button--primary" type="submit" :disabled="saving">
          {{ saving ? '保存中…' : '保存账户' }}
        </button>
      </div>
    </form>
  </dialog>
</template>

<style scoped>
.webhook-hint {
  padding: 0.7rem 0.85rem;
  border-radius: var(--radius-sm);
  background: var(--color-input);
  border: 1px solid var(--color-border-soft);
  font-size: 0.74rem;
}
.webhook-hint p {
  margin: 0.25rem 0 0.4rem;
  color: var(--color-text-muted);
}
.webhook-hint pre {
  margin: 0;
  white-space: pre;
  overflow-x: auto;
  word-break: normal;
  font-size: 0.72rem;
  line-height: 1.45;
  color: var(--color-accent);
}
</style>
