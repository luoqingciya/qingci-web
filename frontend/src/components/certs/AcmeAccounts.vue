<script setup lang="ts">
import { computed, reactive, shallowRef } from 'vue'
import { KeyRound } from '@lucide/vue'
import SelectField from '../SelectField.vue'
import PageState from '../PageState.vue'
import {
  createAcmeAccount, updateAcmeAccount, deleteAcmeAccount,
  type AcmeAccount, type AcmeProviderCode, type SslOverview,
} from '../../api/ssl'
import { useDialog } from '../../composables/useDialog'
import { useToast } from '../../composables/useToast'
import { useCertDialog } from './useCertActions'

const props = defineProps<{ active: boolean; overview: SslOverview; reload: () => Promise<void> }>()
const toast = useToast()
const dialog = useDialog()
const editingAcmeAccount = shallowRef<AcmeAccount>()
const acmeForm = reactive({
  name: '',
  ca_provider: 'letsencrypt' as AcmeProviderCode,
  directory_url: '',
  email: '',
  eab_kid: '',
  eab_hmac_key: '',
})
const { modal, visible, show, onClose, saving, save } = useCertDialog(props.reload, () => {
  acmeForm.eab_hmac_key = ''
})
const currentAcmeMeta = computed(() =>
  props.overview.acme_providers.find(p => p.code === acmeForm.ca_provider),
)

function open(acc?: AcmeAccount) {
  editingAcmeAccount.value = acc
  acmeForm.name = acc?.name ?? ''
  acmeForm.ca_provider = acc?.ca_provider ?? 'letsencrypt'
  acmeForm.directory_url = acc?.directory_url ?? (currentAcmeMeta.value?.directory_url || 'https://acme-v02.api.letsencrypt.org/directory')
  acmeForm.email = acc?.email ?? ''
  acmeForm.eab_kid = acc?.eab_kid ?? ''
  acmeForm.eab_hmac_key = ''
  void show()
}

function onAcmeProviderChange() {
  acmeForm.directory_url = currentAcmeMeta.value?.directory_url || ''
  acmeForm.eab_kid = ''
  acmeForm.eab_hmac_key = ''
}

function submitAcmeForm() {
  return save(async () => {
    const payload = {
      name: acmeForm.name.trim(),
      directory_url: acmeForm.directory_url.trim() || undefined,
      email: acmeForm.email.trim(),
      eab_kid: acmeForm.eab_kid.trim() || undefined,
      eab_hmac_key: acmeForm.eab_hmac_key.trim() || undefined,
    }
    if (!payload.name) throw new Error('请填写 ACME 账户名称')
    if (editingAcmeAccount.value) {
      await updateAcmeAccount(editingAcmeAccount.value.id, payload)
      return 'ACME 账户已更新'
    }
    await createAcmeAccount({ ...payload, ca_provider: acmeForm.ca_provider })
    return 'ACME 账户已创建（已自动生成 ECDSA P-256 账户私钥）'
  }, '保存 ACME 账户失败')
}

async function handleDeleteAcme(acc: AcmeAccount): Promise<void> {
  const confirmed = await dialog.confirm({
    title: '删除 ACME 账户',
    message: `确认删除 ACME 账户「${acc.name}」吗？`,
    confirmText: '确认删除',
    tone: 'danger',
  })
  if (!confirmed) return
  try {
    await deleteAcmeAccount(acc.id)
    toast.success('ACME 账户已删除')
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
        创建时自动通过 Rust <code>ring</code> 生成 ECDSA P-256 账户私钥并加密入库。ZeroSSL 与 Google Trust Services 需填写 EAB 凭据。
      </p>
      <button class="button button--primary button--sm" type="button" @click="open()">新增 ACME 账户</button>
    </div>

    <PageState v-if="!overview.acme_accounts.length" kind="empty" title="尚未添加任何 ACME 账户" />

    <div v-else class="table-wrapper" tabindex="0" role="region" aria-label="ACME 账户列表">
      <table class="data-table">
        <thead>
          <tr>
            <th>名称 / 邮箱</th>
            <th>CA 提供商</th>
            <th>注册状态</th>
            <th class="num-col">引用</th>
            <th class="actions-head">操作</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="acc in overview.acme_accounts" :key="acc.id">
            <th>
              <div class="cell-title">{{ acc.name }}</div>
              <div class="muted cell-sub">{{ acc.email || '—' }}</div>
            </th>
            <td data-label="CA 提供商"><span class="pill pill--info">{{ acc.ca_label }}</span></td>
            <td data-label="注册状态">
              <span class="pill" :class="acc.account_url ? 'pill--ok' : 'pill--muted'">
                {{ acc.account_url ? '已注册' : '待注册' }}
              </span>
            </td>
            <td class="num-col" data-label="引用">{{ acc.ref_count }}</td>
            <td class="actions-cell" data-label="操作">
              <button class="link-btn" type="button" @click="open(acc)">编辑</button>
              <button class="link-btn link-btn--danger" type="button" @click="handleDeleteAcme(acc)">删除</button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
  </section>

  <dialog v-if="visible" ref="modal" @close="onClose" class="cert-dialog modal" aria-labelledby="acme-dialog-title">
    <form class="modal__form" @submit.prevent="submitAcmeForm">
      <h2 id="acme-dialog-title" class="modal__title"><KeyRound aria-hidden="true" />{{ !editingAcmeAccount ? '新增 ACME 账户' : '编辑 ACME 账户' }}</h2>
      <div class="form-row">
        <label class="field">
          <span>账户名称</span>
          <input v-model="acmeForm.name" class="input" type="text" placeholder="例如：Let's Encrypt 正式" autofocus required />
        </label>
        <div class="field">
          <span>CA 提供商</span>
          <SelectField v-model="acmeForm.ca_provider" aria-label="CA 提供商" :disabled="!!editingAcmeAccount" @change="onAcmeProviderChange"
              :options="(overview?.acme_providers ?? []).map(p => ({ value:p.code, label:p.label }))" />
        </div>
      </div>
      <label class="field">
        <span>Directory URL</span>
        <input v-model="acmeForm.directory_url" class="input" type="url" required />
      </label>
      <label class="field">
        <span>联系邮箱（用于接收 CA 到期提醒）</span>
        <input v-model="acmeForm.email" class="input" type="email" placeholder="admin@example.com" />
      </label>
      <template v-if="currentAcmeMeta?.requires_eab || acmeForm.ca_provider === 'custom'">
        <label class="field">
          <span>EAB Key ID（ZeroSSL / GTS 必填）</span>
          <input v-model="acmeForm.eab_kid" class="input" type="text" placeholder="外部账户绑定 KID" />
        </label>
        <label class="field">
          <span>
            EAB HMAC Key（Base64URL）
            <em v-if="editingAcmeAccount?.has_eab_hmac" class="muted">（已配置，留空保留原值）</em>
          </span>
          <input v-model="acmeForm.eab_hmac_key" class="input" type="password" autocomplete="new-password" />
        </label>
      </template>
      <div class="modal__actions">
        <button class="button" type="button" @click="modal?.close()">取消</button>
        <button class="button button--primary" type="submit" :disabled="saving">
          {{ saving ? '保存中…' : '保存账户' }}
        </button>
      </div>
    </form>
  </dialog>
</template>
