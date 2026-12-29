<script setup lang="ts">
import { ref } from 'vue'
import { FileKey2 } from '@lucide/vue'
import { uploadCertificate } from '../../api/ssl'
import { useToast } from '../../composables/useToast'
import { readPem, suggestedPemName, type PemTarget } from './pem'
import { useCertDialog } from './useCertActions'

const emit = defineEmits<{ saved: [] }>()
const toast = useToast()
const uploadForm = ref(emptyUpload())
const pemDragOver = ref(false)
const uploadFullchainName = ref('')
const uploadPrivkeyName = ref('')
const bulkPemInputRef = ref<HTMLInputElement | null>(null)
const fullchainFileRef = ref<HTMLInputElement | null>(null)
const privkeyFileRef = ref<HTMLInputElement | null>(null)
const { modal, visible, show, onClose, saving, save } = useCertDialog(() => emit('saved'), reset)
let chainRead = 0
let keyRead = 0

function emptyUpload() {
  return {
    name: '', fullchain_pem: '', privkey_pem: '',
    auto_deploy: true, deploy_subdir: '', trigger_reload: true,
  }
}

function reset() {
  uploadForm.value = emptyUpload()
  pemDragOver.value = false
  uploadFullchainName.value = ''
  uploadPrivkeyName.value = ''
}

function open() {
  reset()
  void show()
}

async function applyPemFiles(files: File[], target: PemTarget) {
  const form = uploadForm.value
  const chain = target !== 'privkey' ? ++chainRead : 0
  const key = target !== 'fullchain' ? ++keyRead : 0
  let importedCert = false
  let importedKey = false
  let failed = false
  for (const file of files) {
    try {
      const parts = await readPem(file, target)
      // 弹窗关闭、重新选取文件或手动修改后，旧读操作不能写回。
      if (form !== uploadForm.value) return
      if (parts.fullchain && chain === chainRead) {
        form.fullchain_pem = parts.fullchain
        uploadFullchainName.value = file.name
        importedCert = true
      }
      if (parts.privkey && key === keyRead) {
        form.privkey_pem = parts.privkey
        uploadPrivkeyName.value = file.name
        importedKey = true
      }
      if (!form.name.trim() && (parts.fullchain || parts.privkey)) form.name = suggestedPemName(file.name)
    } catch (err) {
      if (form !== uploadForm.value) return
      failed = true
      toast.error(err instanceof Error ? err.message : '读取 PEM 文件失败')
    }
  }
  if (importedCert || importedKey) {
    const label = importedCert ? (importedKey ? '证书链与私钥' : '证书链') : '私钥'
    toast.success('已导入' + label + (target === 'auto' ? '' : '：' + files[0].name))
  } else if (!failed && (chain === chainRead || key === keyRead)) {
    toast.error('未在所选文件中识别到有效的 PEM 证书或私钥块')
  }
}

function onChange(event: Event, target: PemTarget) {
  const input = event.target as HTMLInputElement
  const files = Array.from(input.files ?? [])
  input.value = ''
  if (files.length) void applyPemFiles(files, target)
}

function onPemDrop(event: DragEvent) {
  pemDragOver.value = false
  const files = event.dataTransfer?.files
  if (files?.length) void applyPemFiles(Array.from(files), 'auto')
}

function submitUploadCert() {
  return save(async () => {
    const form = uploadForm.value
    if (!form.name.trim() || !form.fullchain_pem.trim() || !form.privkey_pem.trim()) {
      throw new Error('请填写名称、fullchain PEM 与私钥 PEM')
    }
    await uploadCertificate({ ...form, name: form.name.trim(), deploy_subdir: form.deploy_subdir.trim() || undefined })
    return '证书已上传并完成校验'
  }, '上传证书失败')
}

defineExpose({ open })
</script>

<template>
  <dialog v-if="visible" ref="modal" @close="onClose" class="cert-dialog modal" aria-labelledby="upload-dialog-title">
    <form class="modal__form" @submit.prevent="submitUploadCert">
      <h2 id="upload-dialog-title" class="modal__title"><FileKey2 aria-hidden="true" />手动上传 PEM 证书</h2>
      <div
        class="pem-dropzone"
        :class="{ 'is-dragover': pemDragOver }"
        role="button"
        tabindex="0"
        @click="bulkPemInputRef?.click()"
        @keydown.enter.prevent="bulkPemInputRef?.click()"
        @keydown.space.prevent="bulkPemInputRef?.click()"
        @dragover.prevent="pemDragOver = true"
        @dragleave.prevent="pemDragOver = false"
        @drop.prevent="onPemDrop"
      >
        <input
          ref="bulkPemInputRef"
          type="file"
          multiple
          accept=".pem,.crt,.cer,.key,.txt"
          class="sr-only"
          @change="onChange($event, 'auto')"
        />
        <span>拖拽或点击选择 <code>.pem</code> / <code>.crt</code> / <code>.key</code> 文件（支持同时选证书与私钥，自动识别填入）</span>
      </div>
      <label class="field">
        <span>证书名称</span>
        <input v-model="uploadForm.name" class="input" type="text" placeholder="例如：商业证书 2026" autofocus required />
      </label>
      <div class="field">
        <div class="field__head">
          <label for="upload-fullchain-pem">Fullchain 证书链 PEM</label>
          <div class="field__head-actions">
            <span v-if="uploadFullchainName" class="pem-file-tag">{{ uploadFullchainName }}</span>
            <input
              ref="fullchainFileRef"
              type="file"
              accept=".pem,.crt,.cer,.txt"
              class="sr-only"
              @change="onChange($event, 'fullchain')"
            />
            <button class="button button--sm" type="button" @click="fullchainFileRef?.click()">选择文件</button>
          </div>
        </div>
        <textarea
          id="upload-fullchain-pem"
          v-model="uploadForm.fullchain_pem" @input="chainRead++; uploadFullchainName = ''"
          class="input textarea code-area"
          rows="5"
          placeholder="-----BEGIN CERTIFICATE-----"
          required
        />
      </div>
      <div class="field">
        <div class="field__head">
          <label for="upload-privkey-pem">私钥 PEM（将加密入库，落盘权限 0600）</label>
          <div class="field__head-actions">
            <span v-if="uploadPrivkeyName" class="pem-file-tag">{{ uploadPrivkeyName }}</span>
            <input
              ref="privkeyFileRef"
              type="file"
              accept=".pem,.key,.txt"
              class="sr-only"
              @change="onChange($event, 'privkey')"
            />
            <button class="button button--sm" type="button" @click="privkeyFileRef?.click()">选择文件</button>
          </div>
        </div>
        <textarea
          id="upload-privkey-pem"
          v-model="uploadForm.privkey_pem" @input="keyRead++; uploadPrivkeyName = ''"
          class="input textarea code-area"
          rows="5"
          placeholder="-----BEGIN PRIVATE KEY-----"
          required
        />
      </div>
      <label class="field">
        <span>部署子目录（可选）</span>
        <input v-model="uploadForm.deploy_subdir" class="input" type="text" placeholder="留空按证书主域名生成" />
      </label>
      <div class="checks-row">
        <label class="check"><input v-model="uploadForm.auto_deploy" type="checkbox" /> <span>上传后自动落盘</span></label>
        <label class="check"><input v-model="uploadForm.trigger_reload" type="checkbox" /> <span>落盘后触发重载钩子</span></label>
      </div>
      <div class="modal__actions">
        <button class="button" type="button" @click="modal?.close()">取消</button>
        <button class="button button--primary" type="submit" :disabled="saving">
          {{ saving ? '校验上传中…' : '上传并保存' }}
        </button>
      </div>
    </form>
  </dialog>
</template>

<style scoped>
.pem-dropzone {
  padding: 0.7rem 0.9rem;
  border: 1px dashed var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-input);
  color: var(--color-text-secondary);
  font-size: var(--text-xs);
  text-align: center;
  cursor: pointer;
  transition: border-color 0.15s ease, background 0.15s ease, color 0.15s ease;
}
.pem-dropzone:hover,
.pem-dropzone.is-dragover {
  border-color: var(--color-accent);
  background: var(--color-accent-soft);
  color: var(--color-accent);
}
.field__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
}
.field__head-actions {
  display: inline-flex;
  align-items: center;
  gap: 0.45rem;
}
.pem-file-tag {
  max-width: 11rem;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  padding: 0.1rem 0.45rem;
  border-radius: var(--radius-pill);
  background: var(--color-accent-soft);
  color: var(--color-accent);
  font-size: 0.7rem;
}
.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
  border: 0;
}
</style>
