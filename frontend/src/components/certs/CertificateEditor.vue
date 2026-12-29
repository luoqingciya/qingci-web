<script setup lang="ts">
import { computed, ref, shallowRef } from 'vue'
import { ShieldCheck } from '@lucide/vue'
import SelectField from '../SelectField.vue'
import { createCertificate, issueCertificate, updateCertificate, type SslCertificate, type SslOverview } from '../../api/ssl'
import { certificateDraft, planCertificateSave } from './certificates'
import { useCertDialog } from './useCertActions'

const props = defineProps<{ overview: SslOverview | null }>()
const emit = defineEmits<{ saved: [] }>()
const { modal, visible, show, onClose, saving, save } = useCertDialog(() => emit('saved'))
const editing = shallowRef<SslCertificate>()
const convertToAcme = ref(false)
const showAcmeFields = computed(() => editing.value?.source !== 'manual' || convertToAcme.value)
const certForm = ref(certificateDraft(null))

function open(cert?: SslCertificate, convert = false) {
  editing.value = cert
  convertToAcme.value = cert?.source === 'manual' && convert
  certForm.value = certificateDraft(props.overview, cert, convertToAcme.value)
  void show()
}

function submitCertForm() {
  const current = modal.value
  return save(async () => {
    const plan = planCertificateSave(certForm.value, editing.value, convertToAcme.value)
    if (plan.kind === 'create') {
      await createCertificate(plan.payload)
      return plan.payload.issue_immediately ? '证书已创建并完成签发' : '证书配置已创建'
    }

    await updateCertificate(plan.id, plan.payload)
    if (plan.kind !== 'convert') return '证书配置已更新'
    if (!plan.issue) return '已转为 ACME 自动托管（到期前将自动续签）'
    try {
      await issueCertificate(plan.id)
      return '已转为 ACME 自动托管并完成立即签发'
    } catch (err) {
      // 转换已经生效，失败后返回列表从签发操作重试，避免重复转换。
      current?.close()
      emit('saved')
      throw new Error('已转为 ACME 自动托管，但签发失败' + (err instanceof Error ? '，' + err.message : ''))
    }
  }, '保存证书失败')
}

defineExpose({ open })
</script>

<template>
  <dialog v-if="visible" ref="modal" @close="onClose" class="cert-dialog modal" aria-labelledby="cert-dialog-title">
    <form class="modal__form" @submit.prevent="submitCertForm">
      <h2 id="cert-dialog-title" class="modal__title"><ShieldCheck aria-hidden="true" />{{
          !editing
            ? '申请新 ACME 证书'
            : editing?.source === 'manual' && convertToAcme
              ? '转为 ACME 自动续签'
              : '编辑证书配置'
        }}</h2>
      <div v-if="editing?.source === 'manual'" class="convert-acme-box">
        <label class="check">
          <input v-model="convertToAcme" type="checkbox" />
          <strong>转为 ACME 自动续签</strong>
        </label>
        <p class="convert-acme-box__desc">
          绑定 DNS 与 ACME 账户后将切换为自动托管；现有手动上传的证书在下次续签前会继续保持生效。
        </p>
      </div>
      <label class="field">
        <span>证书名称</span>
        <input v-model="certForm.name" class="input" type="text" placeholder="例如：主站泛域名证书" autofocus required />
      </label>
      <template v-if="showAcmeFields">
        <label class="field">
          <span>域名列表（每行一个，支持 <code>*.example.com</code>）</span>
          <textarea
            v-model="certForm.domainsText"
            class="input textarea"
            rows="3"
            placeholder="example.com&#10;*.example.com"
            required
          />
        </label>
        <div class="form-row">
          <div class="field">
            <span>DNS 账户</span>
            <SelectField v-model="certForm.dns_account_id" aria-label="DNS 账户" placeholder="请选择DNS 账户"
              :options="(overview?.dns_accounts ?? []).map(d => ({ value:d.id, label:d.name, hint:d.provider_label }))" />
          </div>
          <div class="field">
            <span>ACME 账户</span>
            <SelectField v-model="certForm.acme_account_id" aria-label="ACME 账户" placeholder="请选择ACME 账户"
              :options="(overview?.acme_accounts ?? []).map(a => ({ value:a.id, label:a.name, hint:a.ca_label }))" />
          </div>
        </div>
        <div class="form-row">
          <div class="field">
            <span>密钥算法</span>
            <SelectField v-model="certForm.key_type" aria-label="密钥算法"
              :options="[{ value:'ec256', label:'ECDSA P-256（推荐）' }, { value:'ec384', label:'ECDSA P-384' }]" />
          </div>
          <label class="field">
            <span>提前续签天数</span>
            <input v-model.number="certForm.renew_before_days" class="input" type="number" min="1" max="89" />
          </label>
        </div>
      </template>
      <label class="field">
        <span>部署子目录（可选，留空自动按主域名生成）</span>
        <input v-model="certForm.deploy_subdir" class="input" type="text" placeholder="例如 wildcard.example.com" />
      </label>
      <div class="checks-row">
        <label v-if="showAcmeFields" class="check"><input v-model="certForm.auto_renew" type="checkbox" /> <span>到期前自动续签</span></label>
        <label class="check"><input v-model="certForm.auto_deploy" type="checkbox" /> <span>签发后自动落盘</span></label>
        <label class="check"><input v-model="certForm.trigger_reload" type="checkbox" /> <span>落盘后触发重载钩子</span></label>
        <label v-if="!editing || (editing?.source === 'manual' && convertToAcme)" class="check">
          <input v-model="certForm.issue_immediately" type="checkbox" />
          <span>{{ !editing ? '保存后立即发起签发' : '转换后立即使用 ACME 签发替换' }}</span>
        </label>
      </div>
      <div class="modal__actions">
        <button class="button" type="button" @click="modal?.close()">取消</button>
        <button class="button button--primary" type="submit" :disabled="saving">
          {{ saving ? '提交中…' : editing?.source === 'manual' && convertToAcme ? '转换并保存' : '保存' }}
        </button>
      </div>
    </form>
  </dialog>
</template>

<style scoped>
.convert-acme-box {
  padding: 0.7rem 0.85rem;
  border-radius: var(--radius-sm);
  border: 1px solid var(--color-accent-border);
  background: var(--color-accent-soft);
  font-size: var(--text-xs);
}
.convert-acme-box__desc {
  margin: 0.35rem 0 0;
  color: var(--color-text-secondary);
  line-height: 1.45;
}
</style>
