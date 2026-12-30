<script setup lang="ts">
import { computed, reactive, ref } from 'vue'
import { CloudUpload, Save, Unplug } from '@lucide/vue'
import { gitBackup, type GitStorage } from '../../api/gitBackup'
import AdminModal from '../AdminModal.vue'
import { needsCredentials, newStorageForm } from './model'

const props = defineProps<{ saved: GitStorage }>()
const emit = defineEmits<{ close: []; saved: [] }>()
const form = reactive(newStorageForm(props.saved))
const required = computed(() => needsCredentials(props.saved, form) || !!form.access_key || !!form.secret_key)
const dirty = computed(() => !!form.access_key || !!form.secret_key ||
  form.endpoint !== props.saved.endpoint || form.bucket !== props.saved.bucket || form.region !== props.saved.region ||
  form.path_style !== props.saved.path_style || form.prefix !== props.saved.prefix ||
  form.enabled !== props.saved.enabled || form.interval_hours !== props.saved.interval_hours)
const busy = ref<'save' | 'test'>()
const error = ref('')
const tested = ref(false)

async function submit(task: 'save' | 'test') {
  error.value = ''
  tested.value = false
  busy.value = task
  try {
    if (task === 'save') {
      await gitBackup.save({ ...form })
      emit('saved')
    } else {
      await gitBackup.test()
      tested.value = true
    }
  } catch (err) {
    error.value = err instanceof Error ? err.message : '操作失败'
  } finally {
    busy.value = undefined
  }
}
</script>

<template>
  <AdminModal :busy="!!busy" title="对象存储与备份计划" @close="emit('close')" @submit="submit('save')">
    <template #icon><CloudUpload /></template>
    <label class="field">S3 兼容服务地址
      <input v-model.trim="form.endpoint" type="url" class="input" required autofocus
        autocapitalize="off" spellcheck="false" placeholder="https://s3.example.com" />
      <span class="field__hint">填写 HTTPS 地址，不含存储桶、路径或凭据。</span>
    </label>
    <div class="form-row">
      <label class="field">存储桶
        <input v-model.trim="form.bucket" class="input" required minlength="3" maxlength="63"
          autocapitalize="off" spellcheck="false" placeholder="my-backups" />
      </label>
      <label class="field">区域
        <input v-model.trim="form.region" class="input" required maxlength="64" autocapitalize="off" spellcheck="false" placeholder="us-east-1" />
      </label>
      <label class="field">对象前缀
        <input v-model.trim="form.prefix" class="input" autocapitalize="off" spellcheck="false" placeholder="留空存到根目录" />
      </label>
      <label class="control-row">
        <span>路径式访问<small>{{ form.path_style ? '域名/存储桶/对象' : '存储桶.域名/对象' }}</small></span>
        <input v-model="form.path_style" type="checkbox" role="switch" class="admin-switch" />
      </label>
    </div>
    <div>
      <div class="form-row">
        <label class="field">Access Key ID
          <input v-model.trim="form.access_key" class="input" type="password" autocomplete="new-password"
            maxlength="256" :required="required" :placeholder="required ? '请输入访问密钥 ID' : '留空保留'" />
        </label>
        <label class="field">Secret Access Key
          <input v-model="form.secret_key" class="input" type="password" autocomplete="new-password"
            maxlength="4096" :required="required" :placeholder="required ? '请输入访问密钥' : '留空保留'" />
        </label>
      </div>
      <p v-if="saved.has_credentials && needsCredentials(saved, form)" class="hint warning">
        存储目标已变更，请重新填写两项密钥。
      </p>
    </div>
    <div class="schedule">
      <label class="control-row">
        <span>定时上传<small>手动备份始终上传当前快照。</small></span>
        <input v-model="form.enabled" class="admin-switch" type="checkbox" role="switch" />
      </label>
      <label class="field">间隔小时数（1 至 720）
        <input v-model.number="form.interval_hours" type="number" min="1" max="720" step="1" class="input" required />
      </label>
      <p v-if="form.enabled" class="hint">从每个仓库首次变更开始计时。到期时，分支和标签与上次成功备份一致就跳过，包括期间变更后又恢复原状的情况。否则仅上传最新快照，失败后 15 分钟重试。</p>
    </div>
    <p v-if="error" class="hint hint--error" role="alert">{{ error }}</p>
    <p v-else-if="tested && !dirty" class="hint hint--ok" role="status">可访问存储桶。写入权限请通过手动备份确认。</p>
    <p v-else class="hint">连接测试只检查已保存的存储桶，需要 ListBucket 权限，不写入文件。</p>
    <template #actions>
      <button class="button" type="button" :disabled="!!busy || dirty || !saved.configured" @click="submit('test')">
        <Unplug />{{ busy === 'test' ? '测试中…' : '测试连接' }}
      </button>
      <button class="button button--primary" type="submit" :disabled="!!busy || !dirty">
        <Save />{{ busy === 'save' ? '保存中…' : '保存设置' }}
      </button>
    </template>
  </AdminModal>
</template>

<style scoped>
.form-row,.schedule { display:grid; grid-template-columns:repeat(2,minmax(0,1fr)); align-items:end; gap:.65rem 1rem; }
.schedule { padding-top:1rem; border-top:1px solid var(--color-border); }
.schedule p { grid-column:1/-1; }
.control-row { align-self:center; }
@media(max-width:36rem) { .schedule { grid-template-columns:minmax(0,1fr); } }
</style>
